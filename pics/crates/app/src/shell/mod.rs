//! Coque Tauri : fenêtre principale (interface web), canvas natif et commandes IPC.

#[cfg(feature = "bench")]
pub mod bench;
mod clipboard;
mod commands;
mod gestures;
mod native;
mod render;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::{Emitter, Manager};

use crate::dto::{CanvasEvent, CursorEvent, Snapshot};
use crate::error::{ApiError, SessionError};
use crate::prefs::{Prefs, config_dir};
use crate::recents;
use crate::session::Session;

/// Le banc d'essai fait tourner la même application sans fenêtre.
#[cfg(feature = "bench")]
type Runtime = tauri::test::MockRuntime;
#[cfg(not(feature = "bench"))]
type Runtime = tauri::Wry;
pub type AppHandle = tauri::AppHandle<Runtime>;

pub struct AppShared {
    pub session: Mutex<Session>,
    prefs: Mutex<Prefs>,
    prefs_path: PathBuf,
    /// Vignettes des fichiers récents.
    thumbs_dir: PathBuf,
    models_dir: PathBuf,
    recovery_dir: PathBuf,
    actions_dir: PathBuf,
    portable: bool,
    app: AppHandle,
    canvas: Mutex<Option<native::Canvas>>,
    gpu_error: Mutex<Option<String>>,
}

pub type Shared = Arc<AppShared>;

impl AppShared {
    pub fn lock(&self) -> Result<MutexGuard<'_, Session>, ApiError> {
        // Un panic dans un autre thread empoisonne le verrou ; l'état reste cohérent car chaque
        // méthode de `Session` laisse les données valides avant de pouvoir échouer.
        Ok(self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// Comme `lock`, sans attendre : pour ce qui peut sauter un tour (curseur, survol) pendant un long calcul.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, Session>> {
        match self.session.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    pub fn redraw(&self) {
        if let Ok(guard) = self.canvas.lock() {
            if let Some(canvas) = guard.as_ref() {
                canvas.redraw();
            }
        }
    }

    pub fn emit_state(&self) {
        let Ok(session) = self.lock() else { return };
        let snapshot: Snapshot = session.snapshot();
        drop(session);
        let _ = self.app.emit("state:changed", snapshot);
    }

    pub fn emit_cursor(&self, event: CursorEvent) {
        let _ = self.app.emit("cursor:moved", event);
    }

    /// Changement venu de la fenêtre native (molette, glisser) : redessiner et informer l'UI.
    pub fn native_changed(&self) {
        self.redraw();
        self.emit_state();
    }

    pub fn set_gpu_error(&self, message: String) {
        if let Ok(mut slot) = self.gpu_error.lock() {
            *slot = Some(message.clone());
        }
        let _ = self.app.emit("gpu:error", message);
    }

    /// Change les préférences et les écrit. Une erreur d'écriture ne gêne pas le travail en cours.
    pub fn update_prefs(&self, f: impl FnOnce(&mut Prefs)) {
        let mut prefs = self.prefs.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut prefs);
        if let Err(e) = prefs.save(&self.prefs_path) {
            eprintln!("préférences non enregistrées : {e}");
        }
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    pub fn save_prefs(&self) {
        let Ok(session) = self.lock() else { return };
        let (settings, keymap) = (session.settings, session.keymap.clone());
        drop(session);
        self.update_prefs(|p| {
            p.settings = settings;
            p.keymap = keymap;
        });
    }

    /// Ouvre un fichier sans tenir la session pendant le décodage : l'interface reste vivante.
    pub fn open_file(&self, path: &Path) -> Result<(), ApiError> {
        let begun = self.lock()?.open_begin(path)?;
        if let Err(id) = begun {
            let doc = openpics_io::open(path, id).map_err(SessionError::from)?;
            self.lock()?.open_finish(doc);
        }
        self.remember(path);
        Ok(())
    }

    /// Met un fichier en tête des récents, avec sa vignette. À appeler quand il est le document affiché.
    pub fn remember(&self, path: &Path) {
        let thumb = self.lock().ok().and_then(|s| s.doc_thumb(recents::THUMB_SIDE).ok());
        if let Some(image) = thumb {
            let _ = recents::write_thumb(&self.thumbs_dir, path, &image);
        }
        let mut gone = Vec::new();
        self.update_prefs(|p| gone = recents::push(&mut p.recent, path));
        for old in gone {
            let _ = std::fs::remove_file(recents::thumb_file(&self.thumbs_dir, &old));
        }
    }

    /// Pose des images sur le document affiché ; un `.ocv` s'ouvre à part, c'est un document entier.
    pub fn place_files(&self, paths: &[PathBuf]) -> Vec<String> {
        let mut failures = Vec::new();
        for path in paths {
            let ocv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ocv"));
            let empty = self.lock().is_ok_and(|s| !s.has_document());
            let result = if ocv || empty {
                self.open_file(path)
            } else {
                crate::session::read_placeable(path)
                    .and_then(|(name, px)| {
                        self.session.lock().unwrap_or_else(|p| p.into_inner()).place_image(&name, px)
                    })
                    .map_err(ApiError::from)
            };
            if let Err(e) = result {
                failures.push(failure(path, &e));
            }
        }
        failures
    }

    /// Ouvre des fichiers hors du thread appelant (le décodage d'une grande image est long) puis
    /// prévient l'interface.
    pub fn open_paths_in_background(self: &Arc<Self>, paths: Vec<PathBuf>) {
        let shared = Arc::clone(self);
        std::thread::spawn(move || {
            let mut failures = Vec::new();
            for path in paths {
                if let Err(e) = shared.open_file(&path) {
                    failures.push(failure(&path, &e));
                }
            }
            shared.redraw();
            shared.emit_state();
            if !failures.is_empty() {
                let _ = shared.app.emit("open:failed", failures);
            }
        });
    }

    /// Fichiers lâchés sur l'image : l'interface décide quoi en faire.
    pub fn emit_dropped(&self, paths: Vec<PathBuf>) {
        let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        let _ = self.app.emit("files:dropped", paths);
    }

    /// On ferme la fenêtre : `false` s'il reste du travail non enregistré. L'interface demande alors quoi en faire.
    pub fn may_quit(&self) -> bool {
        let unsaved = self.lock().is_ok_and(|s| s.has_unsaved());
        if unsaved {
            let _ = self.app.emit("app:quit", ());
        }
        !unsaved
    }

    pub fn quit(&self) {
        // Le banc n'a pas de boucle d'événements à arrêter proprement.
        #[cfg(feature = "bench")]
        std::process::exit(0);
        #[cfg(not(feature = "bench"))]
        self.app.exit(0);
    }

    /// Un geste sur l'image a été refusé : l'interface dit pourquoi, au lieu de ne rien faire.
    pub fn emit_tool_error(&self, error: SessionError) {
        let _ = self.app.emit("tool:error", ApiError::from(error));
    }

    pub fn emit_canvas(&self, event: CanvasEvent) {
        let _ = self.app.emit("canvas:event", event);
    }
}

/// « photo.jpg » : ce qui ne va pas. Le nom suffit, le chemin complet noierait le message.
fn failure(path: &Path, e: &ApiError) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    format!("« {} » : {}", name.to_string_lossy(), e.message)
}

/// Copie de récupération toutes les 60 s ; une erreur d'écriture ne doit jamais gêner le travail en cours.
fn spawn_autosave(shared: Shared) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            // Photographie sous verrou, écriture sans : on peut continuer à dessiner pendant ce temps.
            let job = shared.lock().ok().and_then(|mut s| s.autosave_begin());
            let Some(job) = job else { continue };
            let ids = job.ids();
            let ok = job.run().is_ok();
            if let Ok(mut session) = shared.lock() {
                session.autosave_end(&ids, ok);
            }
        }
    });
}

fn setup(app: &mut tauri::App<Runtime>) -> Result<(), Box<dyn std::error::Error>> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let default_dir = app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from("."));
    let portable = exe_dir.as_deref().is_some_and(|d| d.join("portable").exists());
    let base_dir = config_dir(exe_dir.as_deref(), default_dir);
    let prefs_path = base_dir.join("prefs.json");
    let models_dir = base_dir.join("models");
    let models_dir_for_session = models_dir.clone();
    let recovery_dir = base_dir.join("recovery");
    let actions_dir = base_dir.join("actions");
    let prefs = Prefs::load(&prefs_path);
    let shared: Shared = Arc::new(AppShared {
        session: Mutex::new(Session::new(prefs.settings, prefs.keymap.clone())),
        prefs: Mutex::new(prefs),
        prefs_path,
        thumbs_dir: base_dir.join("recents"),
        models_dir,
        recovery_dir: recovery_dir.clone(),
        actions_dir,
        portable,
        app: app.handle().clone(),
        canvas: Mutex::new(None),
        gpu_error: Mutex::new(None),
    });
    let expert = shared.prefs().expert;
    if let Ok(mut session) = shared.session.lock() {
        session.expert = expert;
        session.set_recovery_dir(recovery_dir);
        session.set_models_dir(models_dir_for_session);
    }
    spawn_autosave(shared.clone());
    // Lire les polices de Windows prend du temps : c'est fait avant que le premier texte en ait besoin.
    std::thread::spawn(openpics_ops::text::warm_up);
    app.manage(shared.clone());
    match native::Canvas::attach(app.handle(), &shared) {
        Ok(canvas) => {
            if let Ok(mut slot) = shared.canvas.lock() {
                *slot = Some(canvas);
            }
        }
        Err(message) => shared.set_gpu_error(message),
    }
    // « Ouvrir avec OpenPics », ou une image glissée sur l'icône.
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.is_file()).collect();
    if !files.is_empty() {
        shared.open_paths_in_background(files);
    }
    Ok(())
}

/// Les commandes que l'interface peut appeler.
fn commands(builder: tauri::Builder<Runtime>) -> tauri::Builder<Runtime> {
    let builder = builder.setup(setup).on_window_event(|window, event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if window.try_state::<Shared>().is_some_and(|shared| !shared.may_quit()) {
                api.prevent_close();
            }
        }
    });
    builder.invoke_handler(tauri::generate_handler![
        commands::app_status,
        commands::app_snapshot,
        commands::doc_new,
        commands::doc_open,
        commands::doc_save,
        commands::doc_export,
        commands::doc_close,
        commands::doc_activate,
        commands::view_set_canvas,
        commands::view_set_canvas_visible,
        commands::view_canvas_snapshot,
        commands::node_delete,
        commands::artboard_add,
        commands::artboard_set,
        commands::artboard_remove,
        commands::artboard_select,
        commands::artboards_export,
        commands::view_zoom,
        commands::view_zoom_to,
        commands::view_fit,
        commands::view_actual_size,
        commands::view_set_settings,
        commands::guide_drag,
        commands::guide_commit,
        commands::guide_cancel,
        commands::guide_remove,
        commands::guides_clear,
        commands::layer_select,
        commands::layer_add,
        commands::group_add,
        commands::layer_set_group,
        commands::layer_move_step,
        commands::layer_remove,
        commands::layer_move,
        commands::layer_set_props,
        commands::layer_set_styles,
        commands::layer_transform,
        commands::adjustment_add,
        commands::adjustment_set_param,
        commands::adjustment_set_curve,
        commands::adjustment_set_stops,
        commands::adjustment_load_lut,
        commands::adjustment_match,
        commands::filter_preview,
        commands::filter_commit,
        commands::filter_cancel,
        commands::fonts_list,
        commands::recovery_list,
        commands::recovery_restore,
        commands::recovery_discard,
        commands::batch_run,
        commands::image_resize,
        commands::export_scales,
        commands::compare_set,
        commands::script_run,
        commands::record_start,
        commands::record_stop,
        commands::actions_list,
        commands::actions_load,
        commands::actions_save,
        commands::actions_delete,
        commands::folder_images,
        commands::ai_select_subject,
        commands::ai_remove_background,
        commands::ai_inpaint,
        commands::ai_models,
        commands::ai_model_import,
        commands::ai_model_remove,
        commands::text_set,
        commands::text_set_path,
        commands::shape_set_style,
        commands::shape_boolean,
        commands::shape_to_selection,
        commands::shape_export_svg,
        commands::layer_rasterize,
        commands::svg_import,
        commands::mask_add,
        commands::mask_remove,
        commands::mask_set_enabled,
        commands::history_undo,
        commands::history_redo,
        commands::op_apply,
        commands::tool_set,
        commands::select_all,
        commands::select_none,
        commands::select_invert,
        commands::select_feather,
        commands::select_grow,
        commands::tool_finish,
        commands::tool_cancel,
        commands::tool_options_set,
        commands::paint_options_set,
        commands::pan_modifier_set,
        commands::theme_set,
        commands::layer_nudge,
        commands::layer_set_frame,
        commands::layer_align,
        commands::text_insert,
        commands::text_preview,
        commands::layer_preview_props,
        commands::shape_insert,
        commands::layer_drop,
        commands::layer_duplicate,
        commands::layer_merge_down,
        commands::layers_flatten,
        commands::background_add,
        commands::selection_to_layer,
        commands::selection_clear,
        commands::selection_fill,
        commands::selection_to_mask,
        commands::edit_copy,
        commands::edit_cut,
        commands::edit_paste,
        commands::place_files,
        commands::crop_set,
        commands::crop_apply,
        commands::crop_to_selection,
        commands::image_rotate,
        commands::image_flip,
        commands::canvas_resize,
        commands::retouch_preview,
        commands::adjustment_preview,
        commands::adjust_commit,
        commands::adjust_cancel,
        commands::retouch_auto,
        commands::retouch_reset,
        commands::look_set,
        commands::layer_thumb,
        commands::filter_thumb,
        commands::look_thumb,
        commands::histogram,
        commands::export_estimate,
        commands::export_write,
        commands::has_transparency,
        commands::history_goto,
        commands::recents_list,
        commands::recent_thumb,
        commands::recents_clear,
        commands::expert_set,
        commands::app_quit,
        commands::keymap_get,
        commands::keymap_set,
        commands::keymap_reset,
    ])
}

#[cfg(not(feature = "bench"))]
pub fn run() {
    #[cfg(all(windows, not(feature = "bench")))]
    if tauri::webview_version().is_err() {
        return native::missing_webview();
    }
    let result =
        commands(tauri::Builder::default().plugin(tauri_plugin_dialog::init())).build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|handle, event| {
            // Le rendu doit s'arrêter avant que la fenêtre native ne soit détruite.
            if let tauri::RunEvent::Exit = event {
                if let Some(shared) = handle.try_state::<Shared>() {
                    if let Ok(mut slot) = shared.canvas.lock() {
                        if let Some(canvas) = slot.take() {
                            canvas.shutdown();
                        }
                    }
                }
            }
        }),
        Err(e) => eprintln!("OpenPics n'a pas pu démarrer : {e}"),
    }
}
