//! Coque Tauri : fenêtre principale (interface web), moniteurs natifs et commandes.

#[cfg(feature = "bench")]
pub mod bench;
mod commands;
mod native;
mod pics;
mod render;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};

use crate::dto::CanvasRect;
use crate::error::ApiError;
use crate::prefs::{Prefs, config_dir};
use crate::session::Session;
use crate::studio::{Dirs, Out, Studio};
use crate::{recents, session};
use render::RenderMsg;

/// Le banc d'essai fait tourner la même application sans fenêtre.
#[cfg(feature = "bench")]
type Runtime = tauri::test::MockRuntime;
#[cfg(not(feature = "bench"))]
type Runtime = tauri::Wry;
pub type AppHandle = tauri::AppHandle<Runtime>;

pub struct AppShared {
    pub studio: Arc<Studio>,
    prefs: Mutex<Prefs>,
    prefs_path: PathBuf,
    /// Vignettes des projets récents.
    thumbs_dir: PathBuf,
    portable: bool,
    app: AppHandle,
    canvas: Mutex<Option<native::Canvas>>,
    rects: Mutex<[CanvasRect; 2]>,
    gpu_error: Mutex<Option<String>>,
}

pub type Shared = Arc<AppShared>;

/// Le studio parle à l'interface par ici.
struct Bridge {
    app: AppHandle,
    render: Arc<Mutex<Option<std::sync::mpsc::Sender<RenderMsg>>>>,
}

impl Out for Bridge {
    fn event(&self, name: &'static str, payload: serde_json::Value) {
        let _ = self.app.emit(name, payload);
    }
    fn redraw(&self) {
        if let Some(tx) = self.render.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(RenderMsg::Redraw);
        }
    }
}

impl AppShared {
    pub fn redraw(&self) {
        self.studio.redraw();
    }

    pub fn set_gpu_error(&self, message: Option<String>) {
        *self.gpu_error.lock().unwrap_or_else(|e| e.into_inner()) = message.clone();
        let _ = self.app.emit("gpu:error", message);
    }

    /// Change les préférences et les écrit. Une erreur d'écriture ne gêne pas le travail en cours.
    pub fn update_prefs(&self, f: impl FnOnce(&mut Prefs)) {
        let mut prefs = self.prefs.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut prefs);
        if let Err(e) = prefs.save(&self.prefs_path) {
            eprintln!("préférences non enregistrées : {e}");
        }
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn open_project(&self, path: &Path) -> Result<(), ApiError> {
        let s = Session::open(path)?;
        self.studio.drop_recovery();
        self.studio.replace(s);
        self.remember(path);
        Ok(())
    }

    /// Met un projet en tête des récents, avec sa vignette.
    pub fn remember(&self, path: &Path) {
        let cover = self.studio.session().cover();
        if let Some(jpeg) =
            cover.and_then(|(m, t)| self.studio.thumbs.get(&m, t, recents::THUMB_HEIGHT).ok()?.jpeg().ok())
        {
            recents::write_thumb(&self.thumbs_dir, path, &jpeg);
        }
        let mut gone = Vec::new();
        self.update_prefs(|p| gone = recents::push(&mut p.recent, path));
        for old in gone {
            let _ = std::fs::remove_file(recents::thumb_file(&self.thumbs_dir, &old));
        }
    }

    /// Fichiers lâchés sur un moniteur : l'interface décide quoi en faire.
    pub fn emit_dropped(&self, paths: Vec<PathBuf>) {
        let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        let _ = self.app.emit("files:dropped", paths);
    }

    /// On ferme la fenêtre : `false` s'il reste du travail non enregistré. L'interface demande alors quoi en faire.
    pub fn may_quit(&self) -> bool {
        let busy = {
            let s = self.studio.session();
            s.dirty() && !s.is_blank()
        } || self.studio.exporting();
        if busy {
            let _ = self.app.emit("app:quit", ());
        }
        !busy
    }

    pub fn quit(&self) {
        self.studio.drop_recovery();
        // Le banc n'a pas de boucle d'événements à arrêter proprement.
        #[cfg(feature = "bench")]
        std::process::exit(0);
        #[cfg(not(feature = "bench"))]
        self.app.exit(0);
    }

    fn render(&self) -> Option<std::sync::mpsc::Sender<RenderMsg>> {
        self.canvas.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|c| c.tx.clone())
    }
}

/// Copie de secours toutes les 15 s, et contrôle des fichiers du montage.
fn spawn_autosave(studio: Arc<Studio>) {
    std::thread::spawn(move || {
        let mut n = 0_u32;
        loop {
            n = n.wrapping_add(1);
            std::thread::sleep(std::time::Duration::from_secs(1));
            studio.check_images();
            if n % 15 == 0 {
                studio.copy_for_recovery();
                studio.check_files();
            }
        }
    });
}

/// Les modèles de transcription sont posés à côté du programme ; en développement, dans le dépôt.
fn models(exe: Option<&Path>) -> PathBuf {
    let name = Path::new("modeles");
    let near = exe.map(|d| d.join(name)).unwrap_or_default();
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(name);
    if cfg!(debug_assertions) && !near.exists() { here } else { near }
}

fn setup(app: &mut tauri::App<Runtime>) -> Result<(), Box<dyn std::error::Error>> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let default_dir = app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from("."));
    let portable = exe_dir.as_deref().is_some_and(|d| d.join("portable").exists());
    let base = config_dir(exe_dir.as_deref(), default_dir);
    let cache =
        if portable { base.join("cache") } else { app.path().app_cache_dir().unwrap_or_else(|_| base.join("cache")) };
    let prefs_path = base.join("prefs.json");
    let prefs = Prefs::load(&prefs_path);
    let render = Arc::new(Mutex::new(None));
    let bridge = Arc::new(Bridge { app: app.handle().clone(), render: render.clone() });
    let dirs = Dirs { cache, recovery: base.join("secours"), own: base.clone(), models: models(exe_dir.as_deref()) };
    let studio = Studio::new(dirs, prefs.hardware, cfg!(not(feature = "bench")), bridge);
    studio.player.set_volume(prefs.volume);
    studio.set_lights(prefs.proxies);
    studio.quality.store(prefs.quality.into(), std::sync::atomic::Ordering::Relaxed);
    let shared: Shared = Arc::new(AppShared {
        studio: studio.clone(),
        prefs: Mutex::new(prefs),
        prefs_path,
        thumbs_dir: base.join("recents"),
        portable,
        app: app.handle().clone(),
        canvas: Mutex::new(None),
        rects: Mutex::default(),
        gpu_error: Mutex::new(None),
    });
    spawn_autosave(studio);
    // Lire les polices de Windows prend du temps : c'est fait avant que le premier titre en ait besoin.
    std::thread::spawn(openvids_gpu::text::families);
    app.manage(shared.clone());
    match native::Canvas::attach(app.handle(), &shared) {
        Ok(canvas) => {
            *render.lock().unwrap_or_else(|e| e.into_inner()) = Some(canvas.tx.clone());
            *shared.canvas.lock().unwrap_or_else(|e| e.into_inner()) = Some(canvas);
        }
        Err(message) => shared.set_gpu_error(Some(message)),
    }
    // « Ouvrir avec OpenVids », ou des vidéos glissées sur l'icône.
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.is_file()).collect();
    if !files.is_empty() && cfg!(not(feature = "bench")) {
        std::thread::spawn(move || open_files(&shared, &files));
    }
    Ok(())
}

fn open_files(shared: &Shared, files: &[PathBuf]) {
    let project = files.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(session::EXTENSION)));
    let failed: Option<(String, String)> = match project {
        Some(p) => shared.open_project(p).err().map(|e| (p.display().to_string(), e.message)),
        None => {
            let place = Some((openvids_core::edit::Mode::Append, openvids_core::Time::ZERO));
            match shared.studio.import(files, place, None) {
                Ok(i) => i.failed.into_iter().next(),
                Err(e) => Some((String::new(), e.to_string())),
            }
        }
    };
    if let Some(f) = failed {
        let _ = shared.app.emit("open:failed", vec![f]);
    }
}

/// Les commandes que l'interface peut appeler.
fn commands(builder: tauri::Builder<Runtime>) -> tauri::Builder<Runtime> {
    let builder = builder.setup(setup).on_window_event(|window, event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if let Some(shared) = window.try_state::<Shared>() {
                if shared.may_quit() {
                    shared.studio.drop_recovery();
                } else {
                    api.prevent_close();
                }
            }
        }
    });
    builder.invoke_handler(tauri::generate_handler![
        commands::app_status,
        commands::app_quit,
        commands::theme_set,
        commands::prefs_set,
        commands::prefs_ui,
        commands::catalog,
        commands::export_hardware,
        commands::fonts_list,
        commands::project_new,
        commands::project_open,
        commands::project_save,
        commands::project_state,
        commands::recents_list,
        commands::recent_thumb,
        commands::recents_clear,
        commands::recovery_list,
        commands::recovery_restore,
        commands::recovery_discard,
        commands::media_import,
        commands::media_relink,
        commands::media_find,
        commands::media_wave,
        commands::media_thumbs,
        commands::media_align,
        commands::backstage,
        commands::light_make,
        commands::render_start,
        commands::render_stop,
        commands::cache_size,
        commands::cache_clear,
        commands::transcribe,
        commands::task_stop,
        commands::silences,
        commands::scenes,
        commands::pics_edit,
        commands::pics_open,
        commands::captions_import,
        commands::captions_export,
        commands::montage_import,
        commands::montage_export,
        commands::mic_list,
        commands::voice_start,
        commands::voice_state,
        commands::voice_stop,
        commands::level_output,
        commands::level_clips,
        commands::edit_apply,
        commands::edit_preview,
        commands::edit_cancel,
        commands::history_undo,
        commands::history_redo,
        commands::history_go,
        commands::play,
        commands::pause,
        commands::seek,
        commands::loop_set,
        commands::source_open,
        commands::view_set,
        commands::view_visible,
        commands::view_snapshot,
        commands::view_zoom,
        commands::view_overlay,
        commands::view_shot,
        commands::export_start,
        commands::export_cancel,
        commands::export_list,
        commands::export_estimate,
        commands::file_exists,
        commands::reveal,
    ])
}

#[cfg(not(feature = "bench"))]
pub fn run() {
    let result =
        commands(tauri::Builder::default().plugin(tauri_plugin_dialog::init())).build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|handle, event| {
            // Le rendu doit s'arrêter avant que les fenêtres natives ne soient détruites.
            if let tauri::RunEvent::Exit = event {
                if let Some(shared) = handle.try_state::<Shared>() {
                    if let Some(c) = shared.canvas.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        c.shutdown();
                    }
                }
            }
        }),
        Err(e) => eprintln!("OpenVids n'a pas pu démarrer : {e}"),
    }
}
