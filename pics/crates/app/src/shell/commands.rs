//! Commandes IPC. Chaque commande modifie la session puis renvoie l'état complet : le frontend
//! n'a jamais à deviner l'effet d'une action.

use std::path::PathBuf;

use openpics_core::Vec2;
use tauri::State;

use super::Shared;
use crate::dto::{
    AlignTo, AppStatus, AxisDto, CanvasRect, DropPlace, ExportDto, FrameDto, GuideDrag, ImageOp, KeymapDto,
    LayerPropsDto, OpenResult, PaintOptionsDto, RecentDto, ResolvedTheme, SettingsDto, ShapeDto, Snapshot, StyleDto,
    TextDto, ThemeChoice, Tool, ToolOptionsDto, TransformDto,
};
use crate::error::{ApiError, SessionError};
use crate::session::Session;

type ApiResult<T> = Result<T, ApiError>;

/// Applique `f` à la session, redessine, et renvoie l'état. Un réglage encore essayé au curseur est d'abord gardé.
fn mutate(shared: &Shared, f: impl FnOnce(&mut Session) -> Result<(), SessionError>) -> ApiResult<Snapshot> {
    preview(shared, |s| {
        s.adjust_commit()?;
        f(s)
    })
}

/// Comme `mutate`, pour ce qui n'est qu'un essai.
fn preview(shared: &Shared, f: impl FnOnce(&mut Session) -> Result<(), SessionError>) -> ApiResult<Snapshot> {
    let snapshot = {
        let mut session = shared.lock()?;
        f(&mut session)?;
        session.snapshot()
    };
    shared.redraw();
    Ok(snapshot)
}

fn anchor(x: Option<f64>, y: Option<f64>) -> Option<Vec2> {
    x.zip(y).map(|(x, y)| Vec2::new(x, y))
}

#[tauri::command]
pub fn app_status(shared: State<'_, Shared>) -> ApiResult<AppStatus> {
    Ok(AppStatus {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        portable: shared.portable,
        gpu_error: shared.gpu_error.lock().ok().and_then(|g| g.clone()),
        theme: shared.prefs().theme,
        expert: shared.prefs().expert,
    })
}

#[tauri::command]
pub fn app_snapshot(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    Ok(shared.lock()?.snapshot())
}

#[tauri::command]
pub fn doc_new(shared: State<'_, Shared>, name: Option<String>, width: u32, height: u32) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.new_document(name, width, height).map(|_| ()))
}

#[tauri::command]
pub async fn doc_open(shared: State<'_, Shared>, paths: Vec<String>) -> ApiResult<OpenResult> {
    // `async` : Tauri exécute alors la commande hors du thread principal, l'UI ne gèle pas
    // pendant le décodage d'une grande image.
    let mut failures = Vec::new();
    for path in paths.into_iter().map(PathBuf::from) {
        if let Err(e) = shared.open_file(&path) {
            failures.push(format!("{} : {}", path.display(), e.message));
        }
    }
    shared.redraw();
    Ok(OpenResult { snapshot: shared.lock()?.snapshot(), failures })
}

#[tauri::command]
pub async fn doc_save(shared: State<'_, Shared>, path: Option<String>) -> ApiResult<Snapshot> {
    let snapshot = mutate(&shared, |s| s.save_active(path.map(PathBuf::from)))?;
    let saved = snapshot.docs.iter().find(|d| Some(d.id) == snapshot.active_id).and_then(|d| d.path.clone());
    if let Some(path) = saved {
        shared.remember(std::path::Path::new(&path));
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn doc_export(shared: State<'_, Shared>, path: String, jpeg_quality: Option<u8>) -> ApiResult<()> {
    // Aplatissement et encodage sous le verrou : l'UI reste fluide car la commande est asynchrone,
    // mais le document ne peut pas changer pendant l'export, ce qui garantit un fichier cohérent.
    Ok(shared.lock()?.export_active(&PathBuf::from(path), jpeg_quality)?)
}

#[tauri::command]
pub fn doc_close(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.close(id))
}

#[tauri::command]
pub fn doc_activate(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.activate(id))
}

#[tauri::command]
pub fn view_set_canvas(shared: State<'_, Shared>, rect: CanvasRect) -> ApiResult<Snapshot> {
    let snapshot = {
        let mut session = shared.lock()?;
        session.set_ui_scale(rect.scale);
        session.set_canvas(rect.width, rect.height);
        session.snapshot()
    };
    if let Ok(guard) = shared.canvas.lock() {
        if let Some(canvas) = guard.as_ref() {
            canvas.set_bounds(rect);
        }
    }
    Ok(snapshot)
}

/// Image figée du canvas (voir `crate::frame`), envoyée en binaire : pas de JSON pour plusieurs mégaoctets.
#[tauri::command]
pub async fn view_canvas_snapshot(shared: State<'_, Shared>) -> ApiResult<tauri::ipc::Response> {
    let rx = {
        let guard = shared.canvas.lock().map_err(|e| SessionError::InvalidArgument(e.to_string()))?;
        let canvas = guard.as_ref().ok_or_else(|| SessionError::InvalidArgument("aucun canvas".into()))?;
        canvas.request_snapshot().map_err(SessionError::InvalidArgument)?
    };
    // Attente hors verrou, et courte : un menu ne doit jamais attendre l'image figée plus d'un instant.
    let shot = rx
        .recv_timeout(std::time::Duration::from_millis(500))
        .map_err(|e| SessionError::InvalidArgument(e.to_string()))?
        .map_err(SessionError::InvalidArgument)?;
    let bytes = crate::frame::encode(shot.0, shot.1, &shot.2)
        .ok_or_else(|| SessionError::InvalidArgument("image du canvas incohérente".into()))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub fn view_set_canvas_visible(shared: State<'_, Shared>, visible: bool) -> ApiResult<()> {
    if let Ok(guard) = shared.canvas.lock() {
        if let Some(canvas) = guard.as_ref() {
            canvas.set_visible(visible);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn view_zoom(
    shared: State<'_, Shared>,
    zoom_in: bool,
    anchor_x: Option<f64>,
    anchor_y: Option<f64>,
) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.zoom_step(zoom_in, anchor(anchor_x, anchor_y)))
}

#[tauri::command]
pub fn view_zoom_to(shared: State<'_, Shared>, zoom: f64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.zoom_to(zoom, None))
}

#[tauri::command]
pub fn view_fit(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::fit)
}

#[tauri::command]
pub fn view_actual_size(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::actual_size)
}

#[tauri::command]
pub fn view_set_settings(shared: State<'_, Shared>, settings: SettingsDto) -> ApiResult<Snapshot> {
    let snapshot = mutate(&shared, |s| {
        s.settings = settings.into();
        Ok(())
    })?;
    shared.save_prefs();
    Ok(snapshot)
}

#[tauri::command]
pub fn guide_drag(shared: State<'_, Shared>, axis: AxisDto, position: f64) -> ApiResult<GuideDrag> {
    let drag = shared.lock()?.guide_drag(axis.into(), position)?;
    shared.redraw();
    Ok(drag)
}

#[tauri::command]
pub fn guide_commit(shared: State<'_, Shared>, axis: AxisDto, position: f64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.guide_commit(axis.into(), position).map(|_| ()))
}

#[tauri::command]
pub fn guide_cancel(shared: State<'_, Shared>) -> ApiResult<()> {
    shared.lock()?.guide_cancel();
    shared.redraw();
    Ok(())
}

#[tauri::command]
pub fn guide_remove(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.guide_remove(id))
}

#[tauri::command]
pub fn guides_clear(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::guides_clear)
}

#[tauri::command]
pub fn layer_select(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_select(id))
}

#[tauri::command]
pub fn layer_add(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_add().map(|_| ()))
}

#[tauri::command]
pub fn group_add(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.group_add().map(|_| ()))
}

#[tauri::command]
pub fn layer_set_group(shared: State<'_, Shared>, id: u64, group: Option<u64>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_set_group(id, group))
}

#[tauri::command]
pub fn layer_move_step(shared: State<'_, Shared>, id: u64, up: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_move_step(id, up))
}

#[tauri::command]
pub fn layer_remove(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_remove(id))
}

#[tauri::command]
pub fn layer_move(shared: State<'_, Shared>, id: u64, to: usize) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_move(id, to))
}

#[tauri::command]
pub fn layer_set_props(shared: State<'_, Shared>, id: u64, props: LayerPropsDto) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_set_props(id, &props))
}

#[tauri::command]
pub fn layer_set_styles(shared: State<'_, Shared>, id: u64, styles: Vec<StyleDto>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_set_styles(id, &styles))
}

#[tauri::command]
pub async fn layer_transform(shared: State<'_, Shared>, transform: TransformDto) -> ApiResult<Snapshot> {
    // `async` : le rééchantillonnage d'un grand calque ne doit pas figer le thread principal.
    mutate(&shared, |s| s.layer_transform(&transform).map(|_| ()))
}

#[tauri::command]
pub fn adjustment_add(shared: State<'_, Shared>, kind: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.adjustment_add(&kind).map(|_| ()))
}

#[tauri::command]
pub fn adjustment_set_param(shared: State<'_, Shared>, id: u64, param: String, value: f32) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.adjustment_set_param(id, &param, value))
}

#[tauri::command]
pub fn adjustment_set_curve(shared: State<'_, Shared>, id: u64, points: Vec<(f32, f32)>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.adjustment_set_curve(id, points))
}

#[tauri::command]
pub fn adjustment_set_stops(shared: State<'_, Shared>, id: u64, stops: Vec<(f32, String)>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.adjustment_set_stops(id, &stops))
}

#[tauri::command]
pub async fn adjustment_load_lut(shared: State<'_, Shared>, id: u64, path: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.adjustment_load_lut(id, &PathBuf::from(path)))
}

#[tauri::command]
pub async fn adjustment_match(shared: State<'_, Shared>, id: u64, source: u64, reference: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.adjustment_match(id, source, reference))
}

#[tauri::command]
pub async fn filter_preview(shared: State<'_, Shared>, id: String, values: Vec<f32>) -> ApiResult<Snapshot> {
    // Asynchrone : un filtre sur un grand calque ne doit pas figer le thread principal.
    mutate(&shared, |s| s.filter_preview(&id, &values))
}

#[tauri::command]
pub fn filter_commit(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::filter_commit)
}

#[tauri::command]
pub fn filter_cancel(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        s.filter_cancel();
        Ok(())
    })
}

#[tauri::command]
pub async fn fonts_list() -> ApiResult<Vec<String>> {
    // Premier appel : le moteur de texte analyse les polices installées (lent), d'où `async`.
    Ok(openpics_ops::text::families())
}

#[tauri::command]
pub async fn text_set(shared: State<'_, Shared>, id: u64, text: TextDto) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.text_set(id, &text))
}

#[tauri::command]
pub async fn text_preview(shared: State<'_, Shared>, id: u64, text: TextDto) -> ApiResult<Snapshot> {
    preview(&shared, |s| s.text_preview(id, &text))
}

#[tauri::command]
pub fn layer_preview_props(shared: State<'_, Shared>, id: u64, props: LayerPropsDto) -> ApiResult<Snapshot> {
    preview(&shared, |s| s.layer_preview_props(id, &props))
}

#[tauri::command]
pub async fn text_set_path(shared: State<'_, Shared>, id: u64, shape: Option<u64>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.text_set_path(id, shape))
}

#[tauri::command]
pub fn shape_set_style(shared: State<'_, Shared>, id: u64, shape: ShapeDto) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.shape_set_style(id, &shape))
}

#[tauri::command]
pub fn shape_boolean(shared: State<'_, Shared>, a: u64, b: u64, op: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        let op = crate::dto::parse_boolean_op(&op)
            .ok_or_else(|| SessionError::InvalidArgument(format!("opération inconnue : {op}")))?;
        s.shape_boolean(a, b, op)
    })
}

#[tauri::command]
pub fn shape_to_selection(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.shape_to_selection(id))
}

#[tauri::command]
pub fn shape_export_svg(shared: State<'_, Shared>, id: u64, path: String) -> ApiResult<()> {
    Ok(shared.lock()?.shape_export_svg(id, &PathBuf::from(path))?)
}

#[tauri::command]
pub fn layer_rasterize(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_rasterize(id))
}

#[tauri::command]
pub async fn svg_import(shared: State<'_, Shared>, path: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.svg_import(&PathBuf::from(path)).map(|_| ()))
}

#[tauri::command]
pub fn mask_add(shared: State<'_, Shared>, id: u64, reveal: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.mask_add(id, reveal))
}

#[tauri::command]
pub fn mask_remove(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.mask_remove(id))
}

#[tauri::command]
pub fn mask_set_enabled(shared: State<'_, Shared>, id: u64, enabled: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.mask_set_enabled(id, enabled))
}

#[tauri::command]
pub fn history_undo(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.undo().map(|_| ()))
}

#[tauri::command]
pub fn history_redo(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.redo().map(|_| ()))
}

#[tauri::command]
pub async fn op_apply(shared: State<'_, Shared>, op: ImageOp) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.apply_op(op).map(|_| ()))
}

#[tauri::command]
pub fn tool_set(shared: State<'_, Shared>, tool: Tool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        s.set_tool(tool);
        Ok(())
    })
}

#[tauri::command]
pub fn select_all(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::select_all)
}

#[tauri::command]
pub fn select_none(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::deselect)
}

#[tauri::command]
pub fn select_invert(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::select_invert)
}

#[tauri::command]
pub async fn select_feather(shared: State<'_, Shared>, radius: f32) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.select_feather(radius))
}

#[tauri::command]
pub async fn select_grow(shared: State<'_, Shared>, radius: f32, grow: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.select_grow(radius, grow))
}

#[tauri::command]
pub fn tool_finish(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::tool_finish)
}

#[tauri::command]
pub fn tool_cancel(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        s.tool_cancel();
        Ok(())
    })
}

#[tauri::command]
pub fn tool_options_set(shared: State<'_, Shared>, options: ToolOptionsDto) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        s.set_tool_options(options);
        Ok(())
    })
}

#[tauri::command]
pub fn paint_options_set(shared: State<'_, Shared>, options: PaintOptionsDto) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        s.set_paint_options(&options);
        Ok(())
    })
}

#[tauri::command]
pub fn pan_modifier_set(shared: State<'_, Shared>, held: bool) -> ApiResult<()> {
    shared.lock()?.pan_modifier = held;
    Ok(())
}

#[tauri::command]
pub fn theme_set(shared: State<'_, Shared>, choice: ThemeChoice, resolved: ResolvedTheme) -> ApiResult<()> {
    shared.lock()?.theme = resolved;
    shared.update_prefs(|p| p.theme = choice);
    shared.redraw();
    Ok(())
}

#[tauri::command]
pub fn keymap_get(shared: State<'_, Shared>) -> ApiResult<KeymapDto> {
    Ok(shared.lock()?.keymap_dto())
}

#[tauri::command]
pub fn keymap_set(shared: State<'_, Shared>, action: String, chords: Vec<String>) -> ApiResult<KeymapDto> {
    let dto = {
        let mut session = shared.lock()?;
        session.keymap_set(&action, &chords)?;
        session.keymap_dto()
    };
    shared.save_prefs();
    Ok(dto)
}

#[tauri::command]
pub fn keymap_reset(shared: State<'_, Shared>) -> ApiResult<KeymapDto> {
    let dto = {
        let mut session = shared.lock()?;
        session.keymap.reset();
        session.keymap_dto()
    };
    shared.save_prefs();
    Ok(dto)
}

#[tauri::command]
pub async fn ai_select_subject(
    shared: State<'_, Shared>,
    tolerance: f32,
    model: Option<String>,
) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.ai_select_subject_with(tolerance, model.as_deref()))
}

#[tauri::command]
pub async fn ai_remove_background(
    shared: State<'_, Shared>,
    tolerance: f32,
    model: Option<String>,
) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.ai_remove_background_with(tolerance, model.as_deref()))
}

#[tauri::command]
pub async fn ai_inpaint(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::ai_inpaint)
}

fn model_list(shared: &Shared) -> Result<Vec<crate::dto::ModelDto>, SessionError> {
    let store = openpics_ai::ModelStore::new(&shared.models_dir);
    Ok(store
        .catalog()?
        .into_iter()
        .map(|m| crate::dto::ModelDto {
            installed: store.is_installed(&m.id),
            isolates_subject: matches!(
                m.task,
                openpics_ai::Task::BackgroundRemoval | openpics_ai::Task::SubjectSelection
            ),
            task: m.task.label().to_string(),
            id: m.id,
            name: m.name,
            licence: m.licence,
            source: m.source,
            size_bytes: m.size_bytes,
        })
        .collect())
}

#[tauri::command]
pub fn ai_models(shared: State<'_, Shared>) -> ApiResult<Vec<crate::dto::ModelDto>> {
    Ok(model_list(&shared)?)
}

#[tauri::command]
pub async fn ai_model_import(
    shared: State<'_, Shared>,
    id: String,
    path: String,
) -> ApiResult<Vec<crate::dto::ModelDto>> {
    openpics_ai::ModelStore::new(&shared.models_dir)
        .import(&id, std::path::Path::new(&path))
        .map_err(SessionError::from)?;
    Ok(model_list(&shared)?)
}

#[tauri::command]
pub fn ai_model_remove(shared: State<'_, Shared>, id: String) -> ApiResult<Vec<crate::dto::ModelDto>> {
    openpics_ai::ModelStore::new(&shared.models_dir).remove(&id).map_err(SessionError::from)?;
    Ok(model_list(&shared)?)
}

#[tauri::command]
pub fn recovery_list(shared: State<'_, Shared>) -> Vec<crate::recovery::RecoveryDto> {
    crate::recovery::list(&shared.recovery_dir)
}

#[tauri::command]
pub fn recovery_restore(shared: State<'_, Shared>, file: String) -> ApiResult<Snapshot> {
    let dir = shared.recovery_dir.clone();
    mutate(&shared, |s| s.recovery_restore(&dir, &file).map(|_| ()))
}

#[tauri::command]
pub fn recovery_discard(shared: State<'_, Shared>, file: String) -> Vec<crate::recovery::RecoveryDto> {
    crate::recovery::discard(&shared.recovery_dir, &file);
    crate::recovery::list(&shared.recovery_dir)
}

#[tauri::command]
pub async fn batch_run(
    input_dir: String,
    output_dir: String,
    filter: String,
    values: Vec<f32>,
    extension: String,
    jpeg_quality: u8,
) -> ApiResult<crate::batch::BatchReport> {
    // Calcul long : hors du fil de l'interface, et sans tenir le verrou de session.
    let report = tauri::async_runtime::spawn_blocking(move || {
        let files = crate::batch::list_images(std::path::Path::new(&input_dir))?;
        crate::batch::run_filter(&files, std::path::Path::new(&output_dir), &filter, &values, &extension, jpeg_quality)
    })
    .await
    .map_err(|e| SessionError::InvalidArgument(e.to_string()))??;
    Ok(report)
}

#[tauri::command]
pub async fn image_resize(shared: State<'_, Shared>, width: u32, height: u32) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.image_resize(width, height))
}

#[tauri::command]
pub async fn export_scales(
    shared: State<'_, Shared>,
    path: String,
    scales: Vec<f64>,
    jpeg_quality: Option<u8>,
) -> ApiResult<Vec<String>> {
    let session = shared.lock()?;
    let files = session.export_scales(std::path::Path::new(&path), &scales, jpeg_quality)?;
    Ok(files.into_iter().map(|f| f.display().to_string()).collect())
}

#[tauri::command]
pub fn compare_set(shared: State<'_, Shared>, on: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.compare_set(on))
}

#[tauri::command]
pub async fn script_run(shared: State<'_, Shared>, source: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.script_run(&source).map(|_| ()))
}

#[tauri::command]
pub fn record_start(shared: State<'_, Shared>) -> ApiResult<()> {
    shared.lock()?.record_start();
    Ok(())
}

#[tauri::command]
pub fn record_stop(shared: State<'_, Shared>) -> ApiResult<String> {
    Ok(shared.lock()?.record_stop())
}

#[tauri::command]
pub fn actions_list(shared: State<'_, Shared>) -> Vec<String> {
    crate::saved_actions::list(&shared.actions_dir)
}

#[tauri::command]
pub fn actions_load(shared: State<'_, Shared>, name: String) -> ApiResult<String> {
    Ok(crate::saved_actions::load(&shared.actions_dir, &name)?)
}

#[tauri::command]
pub fn actions_save(shared: State<'_, Shared>, name: String, script: String) -> ApiResult<Vec<String>> {
    crate::saved_actions::save(&shared.actions_dir, &name, &script)?;
    Ok(crate::saved_actions::list(&shared.actions_dir))
}

#[tauri::command]
pub fn actions_delete(shared: State<'_, Shared>, name: String) -> ApiResult<Vec<String>> {
    crate::saved_actions::delete(&shared.actions_dir, &name)?;
    Ok(crate::saved_actions::list(&shared.actions_dir))
}

/// Explorateur : les images d'un dossier (non récursif).
#[tauri::command]
pub async fn folder_images(dir: String) -> ApiResult<Vec<String>> {
    let files = crate::batch::list_images(std::path::Path::new(&dir))?;
    Ok(files.into_iter().map(|f| f.display().to_string()).collect())
}

#[tauri::command]
pub fn node_delete(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.node_delete().map(|_| ()))
}

#[tauri::command]
pub fn artboard_add(
    shared: State<'_, Shared>,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    name: Option<String>,
) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.artboard_add(x, y, w, h, name).map(|_| ()))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn artboard_set(
    shared: State<'_, Shared>,
    id: u64,
    name: String,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.artboard_set(id, &name, x, y, w, h))
}

#[tauri::command]
pub fn artboard_remove(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.artboard_remove(id))
}

#[tauri::command]
pub fn artboard_select(shared: State<'_, Shared>, id: Option<u64>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| {
        s.artboard_select(id);
        Ok(())
    })
}

#[tauri::command]
pub async fn artboards_export(
    shared: State<'_, Shared>,
    path: String,
    scales: Vec<f64>,
    jpeg_quality: Option<u8>,
) -> ApiResult<Vec<String>> {
    let session = shared.lock()?;
    let files = session.artboards_export(std::path::Path::new(&path), &scales, jpeg_quality)?;
    Ok(files.into_iter().map(|f| f.display().to_string()).collect())
}

// ---- déplacer, ranger, composer --------------------------------------------------------------------------------------

/// Petite image binaire (voir `crate::frame`) : une vignette n'a pas à passer par du JSON.
fn picture(g: &openpics_core::TileGrid) -> ApiResult<tauri::ipc::Response> {
    let bytes = crate::frame::encode(g.width(), g.height(), &g.to_rgba8())
        .ok_or_else(|| SessionError::InvalidArgument("vignette incohérente".into()))?;
    Ok(tauri::ipc::Response::new(bytes))
}

fn colour(hex: &str) -> Result<[u8; 4], SessionError> {
    crate::dto::parse_hex(hex)
        .map(|c| [c[0], c[1], c[2], 255])
        .ok_or_else(|| SessionError::InvalidArgument(format!("couleur invalide : {hex}")))
}

#[tauri::command]
pub async fn layer_nudge(shared: State<'_, Shared>, dx: f64, dy: f64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_nudge(dx, dy))
}

#[tauri::command]
pub async fn layer_set_frame(shared: State<'_, Shared>, frame: FrameDto) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_set_frame(&frame))
}

#[tauri::command]
pub async fn layer_align(shared: State<'_, Shared>, to: AlignTo) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_align(to))
}

#[tauri::command]
pub async fn text_insert(shared: State<'_, Shared>, text: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.text_insert(&text))
}

#[tauri::command]
pub async fn shape_insert(shared: State<'_, Shared>, shape: Tool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.shape_insert(shape))
}

#[tauri::command]
pub fn layer_drop(shared: State<'_, Shared>, id: u64, target: u64, place: DropPlace) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_drop(id, target, place))
}

#[tauri::command]
pub fn layer_duplicate(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_duplicate(id))
}

#[tauri::command]
pub async fn layer_merge_down(shared: State<'_, Shared>, id: u64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.layer_merge_down(id))
}

#[tauri::command]
pub async fn layers_flatten(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::flatten_all)
}

#[tauri::command]
pub fn background_add(shared: State<'_, Shared>, color: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.background_add(colour(&color)?))
}

#[tauri::command]
pub async fn selection_to_layer(shared: State<'_, Shared>, cut: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.selection_to_layer(cut))
}

#[tauri::command]
pub async fn selection_clear(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::selection_clear)
}

#[tauri::command]
pub async fn selection_fill(shared: State<'_, Shared>, color: String) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.selection_fill(colour(&color)?))
}

#[tauri::command]
pub fn selection_to_mask(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::selection_to_mask)
}

#[tauri::command]
pub async fn edit_copy(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    copy(&shared, Session::copy)
}

#[tauri::command]
pub async fn edit_cut(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    copy(&shared, Session::cut)
}

fn copy(
    shared: &Shared,
    f: impl FnOnce(&mut Session) -> Result<(u32, u32, Vec<u8>), SessionError>,
) -> ApiResult<Snapshot> {
    let mut image = None;
    let snapshot = mutate(shared, |s| f(s).map(|px| image = Some(px)))?;
    if let Some((w, h, px)) = image {
        super::clipboard::set_image(w, h, px);
    }
    Ok(snapshot)
}

/// Colle le dernier calque copié ici, ou ce qu'une autre application a mis dans le presse-papiers depuis.
#[tauri::command]
pub async fn edit_paste(shared: State<'_, Shared>) -> ApiResult<OpenResult> {
    use super::clipboard::{self, Content};
    let mut failures = Vec::new();
    match clipboard::foreign() {
        Some(Content::Image(w, h, px)) => {
            let grid = openpics_core::TileGrid::from_rgba8(w, h, &px)?;
            mutate(&shared, |s| s.place_image("Image collée", grid))?;
        }
        Some(Content::Files(paths)) => failures = shared.place_files(&paths),
        Some(Content::Text(text)) => {
            mutate(&shared, |s| s.text_paste(&text))?;
        }
        None => {
            mutate(&shared, |s| match s.paste()? {
                true => Ok(()),
                false => Err(SessionError::InvalidArgument("le presse-papiers est vide".into())),
            })?;
        }
    }
    shared.redraw();
    Ok(OpenResult { snapshot: shared.lock()?.snapshot(), failures })
}

#[tauri::command]
pub async fn place_files(shared: State<'_, Shared>, paths: Vec<String>) -> ApiResult<OpenResult> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let failures = shared.place_files(&paths);
    shared.redraw();
    Ok(OpenResult { snapshot: shared.lock()?.snapshot(), failures })
}

// ---- cadre de l'image ------------------------------------------------------------------------------------------------

#[tauri::command]
pub fn crop_set(shared: State<'_, Shared>, ratio: Option<f64>, angle: f64) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.crop_set(ratio, angle))
}

#[tauri::command]
pub async fn crop_apply(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::crop_apply)
}

#[tauri::command]
pub async fn crop_to_selection(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::crop_to_selection)
}

#[tauri::command]
pub async fn image_rotate(shared: State<'_, Shared>, clockwise: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.image_rotate(clockwise))
}

#[tauri::command]
pub async fn image_flip(shared: State<'_, Shared>, horizontal: bool) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.image_flip(horizontal))
}

#[tauri::command]
pub async fn canvas_resize(shared: State<'_, Shared>, width: u32, height: u32, anchor: u8) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.canvas_resize(width, height, anchor))
}

// ---- retouche rapide -------------------------------------------------------------------------------------------------

#[tauri::command]
pub fn retouch_preview(shared: State<'_, Shared>, param: String, value: f32) -> ApiResult<Snapshot> {
    preview(&shared, |s| s.retouch_preview(&param, value))
}

#[tauri::command]
pub fn adjustment_preview(shared: State<'_, Shared>, id: u64, param: String, value: f32) -> ApiResult<Snapshot> {
    preview(&shared, |s| s.adjustment_preview(id, &param, value))
}

#[tauri::command]
pub fn adjust_commit(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, |_| Ok(()))
}

#[tauri::command]
pub fn adjust_cancel(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    preview(&shared, |s| {
        s.adjust_cancel();
        Ok(())
    })
}

#[tauri::command]
pub async fn retouch_auto(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::retouch_auto)
}

#[tauri::command]
pub fn retouch_reset(shared: State<'_, Shared>) -> ApiResult<Snapshot> {
    mutate(&shared, Session::retouch_reset)
}

#[tauri::command]
pub async fn look_set(shared: State<'_, Shared>, id: Option<String>) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.look_set(id.as_deref()))
}

#[tauri::command]
pub async fn layer_thumb(shared: State<'_, Shared>, id: u64, side: u32) -> ApiResult<tauri::ipc::Response> {
    let image = shared.lock()?.layer_thumb(id, side)?;
    picture(&image)
}

#[tauri::command]
pub async fn filter_thumb(shared: State<'_, Shared>, id: String, side: u32) -> ApiResult<tauri::ipc::Response> {
    let image = shared.lock()?.filter_thumb(&id, side)?;
    picture(&image)
}

#[tauri::command]
pub async fn look_thumb(shared: State<'_, Shared>, id: Option<String>, side: u32) -> ApiResult<tauri::ipc::Response> {
    let image = shared.lock()?.look_thumb(id.as_deref(), side)?;
    picture(&image)
}

#[tauri::command]
pub async fn histogram(shared: State<'_, Shared>) -> ApiResult<Vec<f32>> {
    Ok(shared.lock()?.histogram()?)
}

#[tauri::command]
pub fn history_goto(shared: State<'_, Shared>, position: usize) -> ApiResult<Snapshot> {
    mutate(&shared, |s| s.history_goto(position))
}

// ---- export ----------------------------------------------------------------------------------------------------------

/// Poids du fichier que donnerait cet export, en octets : on l'encode pour de vrai, sans l'écrire.
#[tauri::command]
pub async fn export_estimate(shared: State<'_, Shared>, options: ExportDto) -> ApiResult<f64> {
    let job = shared.lock()?.export_prepare(&options)?;
    Ok(job.encode()?.len() as f64)
}

/// Écrit l'export et renvoie son poids. La session n'est tenue que le temps de photographier le document.
#[tauri::command]
pub async fn export_write(shared: State<'_, Shared>, options: ExportDto, path: String) -> ApiResult<f64> {
    let job = shared.lock()?.export_prepare(&options)?;
    Ok(job.write(std::path::Path::new(&path))? as f64)
}

#[tauri::command]
pub async fn has_transparency(shared: State<'_, Shared>) -> ApiResult<bool> {
    Ok(shared.lock()?.has_transparency()?)
}

// ---- accueil et préférences ------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn recents_list(shared: State<'_, Shared>) -> ApiResult<Vec<RecentDto>> {
    Ok(crate::recents::list(&shared.prefs().recent, &shared.thumbs_dir))
}

/// Vignette d'un fichier récent. Seuls les fichiers de la liste sont lisibles par ce chemin.
#[tauri::command]
pub async fn recent_thumb(shared: State<'_, Shared>, path: String) -> ApiResult<tauri::ipc::Response> {
    let path = PathBuf::from(path);
    if !shared.prefs().recent.contains(&path) {
        return Err(SessionError::InvalidArgument("fichier absent des récents".into()).into());
    }
    let image =
        openpics_io::read_image(&crate::recents::thumb_file(&shared.thumbs_dir, &path)).map_err(SessionError::from)?;
    picture(&image)
}

/// Retire un fichier des récents, ou tous. Les fichiers eux-mêmes ne sont pas touchés.
#[tauri::command]
pub async fn recents_clear(shared: State<'_, Shared>, path: Option<String>) -> ApiResult<Vec<RecentDto>> {
    let path = path.map(PathBuf::from);
    let mut gone = Vec::new();
    shared.update_prefs(|p| {
        let (out, keep) = std::mem::take(&mut p.recent).into_iter().partition(|f| path.as_ref().is_none_or(|x| x == f));
        gone = out;
        p.recent = keep;
    });
    for f in gone {
        let _ = std::fs::remove_file(crate::recents::thumb_file(&shared.thumbs_dir, &f));
    }
    Ok(crate::recents::list(&shared.prefs().recent, &shared.thumbs_dir))
}

/// Quitte pour de bon : ce qui n'est pas enregistré est abandonné.
#[tauri::command]
pub fn app_quit(shared: State<'_, Shared>) -> ApiResult<()> {
    shared.lock()?.close_all()?;
    shared.quit();
    Ok(())
}

#[tauri::command]
pub fn expert_set(shared: State<'_, Shared>, on: bool) -> ApiResult<()> {
    shared.lock()?.expert = on;
    shared.update_prefs(|p| p.expert = on);
    // Le cadre du fond apparaît ou disparaît.
    shared.native_changed();
    Ok(())
}
