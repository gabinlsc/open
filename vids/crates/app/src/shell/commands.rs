//! Commandes appelées par l'interface. Tout ce qui est long part sur un fil à part : l'interface ne se fige jamais.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use openvids_core::edit::{Done, Mode, Op};
use openvids_core::effects::{CROSSFADES, EFFECTS, TITLE_MOVES, TRANSITIONS};
use openvids_core::{Blend, Id, Time};
use openvids_media::{VideoCodec, hardware_encoder};
use tauri::State;
use tauri::ipc::Response;

use super::Shared;
use super::render::{Frame, RenderMsg};
use crate::dto::*;
use crate::engine::backstage::Backstage;
use crate::engine::export::ExportSettings;
use crate::engine::voice::{self, VoiceState};
use crate::error::ApiError;
use crate::handles::Overlay;
use crate::session::Session;
use crate::studio::json;
use crate::{recents, recovery};

type Reply<T> = Result<T, ApiError>;

async fn heavy<T: Send + 'static>(f: impl FnOnce() -> Reply<T> + Send + 'static) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .unwrap_or_else(|_| Err(ApiError::new("crash", "Cette action s'est arrêtée de façon inattendue.")))
}

#[tauri::command]
pub fn app_status(shared: State<'_, Shared>) -> AppStatus {
    AppStatus {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        portable: shared.portable,
        gpu_error: shared.gpu_error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        prefs: shared.prefs(),
    }
}

#[tauri::command]
pub fn app_quit(shared: State<'_, Shared>) {
    shared.quit();
}

#[tauri::command]
pub fn theme_set(shared: State<'_, Shared>, theme: ThemeChoice, resolved: ResolvedTheme) {
    if shared.prefs().theme != theme {
        shared.update_prefs(|p| p.theme = theme);
    }
    shared.studio.set_screens(|s| s.theme = resolved);
}

/// Préférences que le moteur doit connaître. Ce qui n'est pas donné ne change pas.
#[tauri::command]
pub fn prefs_set(
    shared: State<'_, Shared>,
    expert: Option<bool>,
    hardware: Option<bool>,
    quality: Option<u8>,
    volume: Option<f32>,
    proxies: Option<bool>,
) {
    let s = &shared.studio;
    if let Some(on) = hardware {
        s.hardware.store(on, Ordering::Release);
        s.bank.set_hardware(on);
        s.worker.hardware.store(on, Ordering::Release);
    }
    if let Some(on) = proxies {
        s.set_lights(on);
    }
    if let Some(q) = quality {
        s.quality.store(q.clamp(1, 4).into(), Ordering::Relaxed);
        s.redraw();
    }
    if let Some(v) = volume {
        s.player.set_volume(v);
    }
    shared.update_prefs(|p| {
        p.expert = expert.unwrap_or(p.expert);
        p.hardware = hardware.unwrap_or(p.hardware);
        p.quality = quality.unwrap_or(p.quality).clamp(1, 4);
        p.volume = volume.unwrap_or(p.volume).clamp(0.0, 1.0);
        p.proxies = proxies.unwrap_or(p.proxies);
    });
}

#[tauri::command]
pub fn prefs_ui(shared: State<'_, Shared>, key: String, value: serde_json::Value) {
    shared.update_prefs(|p| {
        if value.is_null() {
            p.ui.remove(&key);
        } else {
            p.ui.insert(key, value);
        }
    });
}

#[tauri::command]
pub fn catalog() -> Catalog {
    Catalog {
        effects: EFFECTS,
        transitions: TRANSITIONS,
        crossfades: CROSSFADES,
        title_moves: TITLE_MOVES,
        blends: Blend::ALL.iter().map(|(b, _, label)| (*b, *label)).collect(),
    }
}

/// Par format d'export, l'encodeur de la carte graphique. À part du catalogue : essayer les pilotes prend du temps.
#[tauri::command]
pub async fn export_hardware() -> Reply<Vec<(String, String)>> {
    heavy(|| {
        let known = [("h264", VideoCodec::H264), ("h265", VideoCodec::H265), ("av1", VideoCodec::Av1)];
        Ok(known.iter().filter_map(|(n, c)| Some(((*n).to_owned(), hardware_encoder(*c)?.to_owned()))).collect())
    })
    .await
}

#[tauri::command]
pub async fn fonts_list() -> Reply<Vec<String>> {
    heavy(|| Ok(openvids_gpu::text::families())).await
}

// ─── Projet ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn project_state(shared: State<'_, Shared>) -> Snapshot {
    shared.studio.session().snapshot()
}

#[tauri::command]
pub fn project_new(shared: State<'_, Shared>, name: String) -> Snapshot {
    shared.studio.drop_recovery();
    let p = openvids_core::Project { name, ..Default::default() };
    shared.studio.replace(Session::new(p, None, true));
    shared.studio.session().snapshot()
}

#[tauri::command]
pub async fn project_open(shared: State<'_, Shared>, path: String) -> Reply<Snapshot> {
    let shared = shared.inner().clone();
    heavy(move || {
        shared.open_project(&PathBuf::from(path))?;
        Ok(shared.studio.session().snapshot())
    })
    .await
}

#[tauri::command]
pub async fn project_save(shared: State<'_, Shared>, path: Option<String>) -> Reply<Snapshot> {
    let shared = shared.inner().clone();
    heavy(move || {
        let path = shared.studio.session().save(path.map(PathBuf::from).as_deref())?;
        shared.studio.drop_recovery();
        shared.remember(&path);
        shared.studio.changed();
        Ok(shared.studio.session().snapshot())
    })
    .await
}

#[tauri::command]
pub fn recents_list(shared: State<'_, Shared>) -> Vec<RecentDto> {
    recents::list(&shared.prefs().recent, &shared.thumbs_dir)
}

#[tauri::command]
pub fn recent_thumb(shared: State<'_, Shared>, path: String) -> Response {
    Response::new(std::fs::read(recents::thumb_file(&shared.thumbs_dir, &PathBuf::from(path))).unwrap_or_default())
}

#[tauri::command]
pub fn recents_clear(shared: State<'_, Shared>) {
    let mut gone = vec![];
    shared.update_prefs(|p| gone = std::mem::take(&mut p.recent));
    for p in gone {
        let _ = std::fs::remove_file(recents::thumb_file(&shared.thumbs_dir, &p));
    }
}

#[tauri::command]
pub fn recovery_list(shared: State<'_, Shared>) -> Vec<RecoveryDto> {
    recovery::list(&shared.studio.dirs.recovery)
}

#[tauri::command]
pub async fn recovery_restore(shared: State<'_, Shared>, file: String) -> Reply<Snapshot> {
    let shared = shared.inner().clone();
    heavy(move || {
        let dir = shared.studio.dirs.recovery.clone();
        let (project, _, path) = recovery::load(&dir, &file)?;
        shared.studio.replace(Session::new(project, path, false));
        // Notre propre copie prend le relais avant que l'ancienne ne parte.
        shared.studio.copy_for_recovery();
        recovery::discard(&dir, &file);
        Ok(shared.studio.session().snapshot())
    })
    .await
}

#[tauri::command]
pub fn recovery_discard(shared: State<'_, Shared>, file: String) {
    recovery::discard(&shared.studio.dirs.recovery, &file);
}

// ─── Médias ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn media_import(
    shared: State<'_, Shared>,
    paths: Vec<String>,
    mode: Option<Mode>,
    at: Option<Time>,
    bin: Option<Id>,
) -> Reply<Imported> {
    let studio = shared.studio.clone();
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    heavy(move || Ok(studio.import(&paths, mode.map(|m| (m, at.unwrap_or_default())), bin)?)).await
}

// ─── Sous-titres ────────────────────────────────────────────────────────────

/// Rend le nombre de sous-titres écrits ; rien : arrêté en route.
#[tauri::command]
pub async fn transcribe(shared: State<'_, Shared>, language: Option<String>) -> Reply<Option<usize>> {
    let studio = shared.studio.clone();
    heavy(move || studio.transcribe(language)).await
}

/// Arrête l'analyse en cours, quelle qu'elle soit.
#[tauri::command]
pub fn task_stop(shared: State<'_, Shared>) {
    shared.studio.task_stop();
}

/// Rien : arrêté en route.
#[tauri::command]
pub async fn silences(shared: State<'_, Shared>, settings: QuietSettings) -> Reply<Option<Quiet>> {
    let studio = shared.studio.clone();
    heavy(move || studio.silences(&settings)).await
}

#[tauri::command]
pub async fn scenes(shared: State<'_, Shared>, ids: Vec<Id>, keen: f64) -> Reply<Option<Vec<Time>>> {
    let studio = shared.studio.clone();
    heavy(move || studio.scenes(&ids, keen)).await
}

/// Prépare pour OpenPics la photo de ce clip, ou l'image du film à cet instant. Rend le fichier à ouvrir.
#[tauri::command]
pub async fn pics_edit(shared: State<'_, Shared>, clip: Option<Id>, t: Time) -> Reply<PathBuf> {
    let studio = shared.studio.clone();
    heavy(move || studio.to_pics(clip, t)).await
}

/// Rend faux si OpenPics est introuvable. `program` : où il est, si l'utilisateur vient de le montrer.
#[tauri::command]
pub fn pics_open(shared: State<'_, Shared>, file: PathBuf, program: Option<PathBuf>) -> bool {
    if program.is_some() {
        shared.update_prefs(|p| p.pics = program);
    }
    super::pics::open(&file, shared.prefs().pics.as_deref())
}

#[tauri::command]
pub async fn captions_import(shared: State<'_, Shared>, path: String) -> Reply<usize> {
    let studio = shared.studio.clone();
    heavy(move || studio.captions_import(&PathBuf::from(path))).await
}

#[tauri::command]
pub async fn captions_export(shared: State<'_, Shared>, path: String) -> Reply<()> {
    let studio = shared.studio.clone();
    heavy(move || studio.captions_export(&PathBuf::from(path))).await
}

#[tauri::command]
pub async fn montage_import(shared: State<'_, Shared>, path: String) -> Reply<Snapshot> {
    let studio = shared.studio.clone();
    heavy(move || {
        studio.montage_import(&PathBuf::from(path))?;
        Ok(studio.session().snapshot())
    })
    .await
}

#[tauri::command]
pub async fn montage_export(shared: State<'_, Shared>, format: String, path: Option<String>) -> Reply<Vec<Left>> {
    let studio = shared.studio.clone();
    heavy(move || studio.montage_export(&format, path.map(PathBuf::from).as_deref())).await
}

// ─── Voix off et volume ─────────────────────────────────────────────────────

#[tauri::command]
pub async fn mic_list() -> Reply<Vec<String>> {
    heavy(|| Ok(voice::microphones())).await
}

#[tauri::command]
pub async fn voice_start(shared: State<'_, Shared>, mic: Option<String>, at: Time, heard: bool) -> Reply<()> {
    let studio = shared.studio.clone();
    heavy(move || studio.voice_start(mic, at, heard)).await
}

#[tauri::command]
pub fn voice_state(shared: State<'_, Shared>) -> VoiceState {
    shared.studio.voice_state()
}

#[tauri::command]
pub async fn voice_stop(shared: State<'_, Shared>, keep: bool) -> Reply<Vec<Id>> {
    let studio = shared.studio.clone();
    heavy(move || studio.voice_stop(keep)).await
}

/// Amène le film à ce niveau perçu, en LUFS. Rend le niveau obtenu et la crête.
#[tauri::command]
pub async fn level_output(shared: State<'_, Shared>, target: f64) -> Reply<(f64, f64)> {
    let studio = shared.studio.clone();
    heavy(move || studio.level_output(target).map(|l| (l.lufs, l.peak))).await
}

#[tauri::command]
pub async fn level_clips(shared: State<'_, Shared>, ids: Vec<Id>, target: f64) -> Reply<usize> {
    let studio = shared.studio.clone();
    heavy(move || studio.level_clips(&ids, target)).await
}

#[tauri::command]
pub async fn media_relink(shared: State<'_, Shared>, id: Id, path: String) -> Reply<usize> {
    let studio = shared.studio.clone();
    heavy(move || studio.relink(id, &PathBuf::from(path))).await
}

#[tauri::command]
pub async fn media_find(shared: State<'_, Shared>, folder: String) -> Reply<usize> {
    let studio = shared.studio.clone();
    heavy(move || studio.find_in(&PathBuf::from(folder))).await
}

#[tauri::command]
pub async fn media_wave(shared: State<'_, Shared>, id: Id) -> Reply<Response> {
    let studio = shared.studio.clone();
    heavy(move || Ok(Response::new(studio.wave(id)?.iter().map(|v| *v as u8).collect::<Vec<u8>>()))).await
}

/// Vignettes en JPEG, chacune précédée de sa longueur en octets (u32 petit-boutiste). Longueur nulle : illisible.
#[tauri::command]
pub async fn media_thumbs(shared: State<'_, Shared>, id: Id, times: Vec<Time>, height: u32) -> Reply<Response> {
    let studio = shared.studio.clone();
    heavy(move || {
        let media = studio.session().committed().media(id).cloned();
        let mut out = Vec::new();
        for t in times {
            let jpeg =
                media.as_ref().and_then(|m| studio.thumbs.get(m, t, height).ok()?.jpeg().ok()).unwrap_or_default();
            out.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
            out.extend_from_slice(&jpeg);
        }
        Ok(Response::new(out))
    })
    .await
}

/// Début de chaque média par rapport au premier, d'après leur son. Rien pour ceux qui ne se ressemblent pas.
#[tauri::command]
pub async fn media_align(shared: State<'_, Shared>, ids: Vec<Id>) -> Reply<Vec<Option<Time>>> {
    let studio = shared.studio.clone();
    heavy(move || studio.align(&ids)).await
}

// ─── Coulisses ──────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn backstage(shared: State<'_, Shared>) -> Reply<Backstage> {
    Ok(shared.studio.backstage())
}

/// Fait une copie légère de ces médias, même s'ils ne sont pas lourds.
#[tauri::command]
pub async fn light_make(shared: State<'_, Shared>, ids: Vec<Id>) -> Reply<()> {
    let s = &shared.studio;
    let p = s.session().committed().clone();
    s.worker.want_lights(&p, Some(&ids));
    s.emit("backstage:changed", json(&s.backstage()));
    Ok(())
}

/// Prépare l'image entre deux points. `all` : même ce qui se lit sans peine. Rend le nombre de morceaux à faire.
#[tauri::command]
pub async fn render_start(shared: State<'_, Shared>, a: Time, b: Time, all: bool) -> Reply<u32> {
    Ok(shared.studio.render(a, b, all))
}

#[tauri::command]
pub async fn render_stop(shared: State<'_, Shared>) -> Reply<()> {
    let s = &shared.studio;
    s.worker.stop_renders();
    s.emit("backstage:changed", json(&s.backstage()));
    Ok(())
}

/// Place occupée par les copies et les rendus, en octets.
#[tauri::command]
pub async fn cache_size(shared: State<'_, Shared>) -> Reply<u64> {
    let s = shared.studio.clone();
    heavy(move || Ok(s.worker.size())).await
}

#[tauri::command]
pub async fn cache_clear(shared: State<'_, Shared>) -> Reply<()> {
    let s = shared.studio.clone();
    heavy(move || {
        s.worker.clear();
        s.changed();
        Ok(())
    })
    .await
}

// ─── Montage ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn edit_apply(shared: State<'_, Shared>, op: Op) -> Reply<Done> {
    Ok(shared.studio.apply(op)?)
}

/// Essai pendant un geste : rend la séquence telle qu'elle serait.
#[tauri::command]
pub async fn edit_preview(shared: State<'_, Shared>, op: Op, quiet: Option<bool>) -> Reply<Option<Sketch>> {
    let s = shared.studio.preview(op)?;
    Ok(if quiet == Some(true) { None } else { s })
}

#[tauri::command]
pub async fn edit_cancel(shared: State<'_, Shared>) -> Reply<()> {
    shared.studio.cancel();
    Ok(())
}

#[tauri::command]
pub async fn history_undo(shared: State<'_, Shared>) -> Reply<Option<&'static str>> {
    Ok(shared.studio.undo())
}

#[tauri::command]
pub async fn history_redo(shared: State<'_, Shared>) -> Reply<Option<&'static str>> {
    Ok(shared.studio.redo())
}

#[tauri::command]
pub async fn history_go(shared: State<'_, Shared>, at: u32) -> Reply<()> {
    shared.studio.session().go(at as usize);
    shared.studio.changed();
    Ok(())
}

// ─── Lecture ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn play(shared: State<'_, Shared>, monitor: Which, speed: f64) -> Reply<()> {
    shared.studio.play(monitor, speed);
    Ok(())
}

#[tauri::command]
pub async fn pause(shared: State<'_, Shared>) -> Reply<()> {
    shared.studio.pause();
    Ok(())
}

#[tauri::command]
pub async fn seek(shared: State<'_, Shared>, monitor: Which, t: Time) -> Reply<()> {
    shared.studio.focus(monitor);
    shared.studio.seek(monitor, t);
    Ok(())
}

#[tauri::command]
pub async fn loop_set(shared: State<'_, Shared>, monitor: Which, range: Option<(Time, Time)>) -> Reply<()> {
    shared.studio.set_loop(monitor, range);
    Ok(())
}

#[tauri::command]
pub async fn source_open(shared: State<'_, Shared>, id: Option<Id>) -> Reply<()> {
    shared.studio.open_source(id);
    Ok(())
}

// ─── Moniteurs ──────────────────────────────────────────────────────────────

#[tauri::command]
pub fn view_set(shared: State<'_, Shared>, monitor: Which, rect: CanvasRect, dpr: f64) {
    let used = rect.width > 0 && rect.height > 0;
    if let Some(r) = shared.rects.lock().unwrap_or_else(|e| e.into_inner()).get_mut(monitor.index()) {
        *r = rect;
    }
    shared.studio.set_screens(|s| {
        let i = monitor.index();
        if let (Some(size), Some(visible)) = (s.size.get_mut(i), s.visible.get_mut(i)) {
            *visible = used;
            if used {
                *size = (rect.width, rect.height);
            }
        }
        s.dpr = dpr.clamp(0.5, 8.0);
    });
    if let Some(c) = shared.canvas.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        c.set_bounds(monitor, rect);
    }
}

#[tauri::command]
pub fn view_visible(shared: State<'_, Shared>, visible: bool) {
    let used = shared.rects.lock().unwrap_or_else(|e| e.into_inner()).map(|r| visible && r.width > 0 && r.height > 0);
    if let Some(c) = shared.canvas.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        c.set_visible(used);
    }
}

async fn ask(
    shared: &Shared,
    make: impl FnOnce(std::sync::mpsc::Sender<Option<Frame>>) -> RenderMsg,
) -> Reply<Response> {
    let (reply, rx) = std::sync::mpsc::channel();
    let gone = || ApiError::new("gpu", "L'image n'est pas disponible.");
    shared.render().ok_or_else(gone)?.send(make(reply)).map_err(|_| gone())?;
    heavy(move || {
        let (w, h, px) = rx.recv_timeout(Duration::from_secs(5)).ok().flatten().ok_or_else(gone)?;
        let mut out = Vec::with_capacity(8 + px.len());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&px);
        Ok(Response::new(out))
    })
    .await
}

/// Ce que montre la fenêtre d'un moniteur, pour l'image figée sous les menus : largeur, hauteur, pixels.
#[tauri::command]
pub async fn view_snapshot(shared: State<'_, Shared>, monitor: Which) -> Reply<Response> {
    ask(&shared, |r| RenderMsg::Snapshot(monitor, r)).await
}

/// L'image composée, sans poignées ni bords, réduite à cette largeur.
#[tauri::command]
pub async fn view_shot(shared: State<'_, Shared>, monitor: Which, width: u32) -> Reply<Response> {
    ask(&shared, |r| RenderMsg::Shot(monitor, width, r)).await
}

#[tauri::command]
pub fn view_zoom(shared: State<'_, Shared>, monitor: Which, scale: Option<f64>) {
    if let Some(m) = shared.studio.monitors().list.get_mut(monitor.index()) {
        m.zoom = crate::studio::Zoom { scale: scale.map(|k| k.clamp(0.05, 16.0)), pan: (0.0, 0.0) };
    }
    shared.redraw();
}

#[tauri::command]
pub fn view_overlay(shared: State<'_, Shared>, overlay: Overlay) {
    shared.studio.handles().overlay = overlay;
    shared.redraw();
}

// ─── Export ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn export_start(shared: State<'_, Shared>, settings: ExportSettings, sequence: Option<Id>) -> u32 {
    shared.studio.export(settings, sequence)
}

#[tauri::command]
pub fn export_cancel(shared: State<'_, Shared>, id: u32) {
    shared.studio.cancel_job(id);
}

#[tauri::command]
pub fn export_list(shared: State<'_, Shared>) -> Vec<JobDto> {
    shared.studio.jobs()
}

/// Poids attendu, en octets.
#[tauri::command]
pub fn export_estimate(settings: ExportSettings, length: Time) -> u64 {
    settings.estimate(length)
}

#[tauri::command]
pub fn file_exists(path: String) -> bool {
    PathBuf::from(path).exists()
}

/// Montre un fichier dans l'explorateur de Windows.
#[tauri::command]
pub fn reveal(path: String) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // L'explorateur a sa propre syntaxe : les guillemets entourent le chemin seul.
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.replace('"', "")))
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}
