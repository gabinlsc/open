// Seul point de contact avec le cœur Rust. Aucune donnée de pixels ne transite par ici : le
// frontend envoie des intentions et reçoit des métadonnées.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppStatus } from "./gen/AppStatus";
import type { ApiError } from "./gen/ApiError";
import type { AdjustmentDto } from "./gen/AdjustmentDto";
import type { AxisDto } from "./gen/AxisDto";
import type { BlendInfo } from "./gen/BlendInfo";
import type { CanvasRect } from "./gen/CanvasRect";
import type { CursorEvent } from "./gen/CursorEvent";
import type { FilterInfoDto } from "./gen/FilterInfoDto";
import type { GuideDrag } from "./gen/GuideDrag";
import type { ImageOp } from "./gen/ImageOp";
import type { KeymapDto } from "./gen/KeymapDto";
import type { LayerDto } from "./gen/LayerDto";
import type { LayerPropsDto } from "./gen/LayerPropsDto";
import type { OpenResult } from "./gen/OpenResult";
import type { PaintOptionsDto } from "./gen/PaintOptionsDto";
import type { ResolvedTheme } from "./gen/ResolvedTheme";
import type { SettingsDto } from "./gen/SettingsDto";
import type { StyleDto } from "./gen/StyleDto";
import type { Snapshot } from "./gen/Snapshot";
import type { ThemeChoice } from "./gen/ThemeChoice";
import type { TransformDto } from "./gen/TransformDto";
import type { AlignTo } from "./gen/AlignTo";
import type { ArtboardDto } from "./gen/ArtboardDto";
import type { CanvasEvent } from "./gen/CanvasEvent";
import type { CropDto } from "./gen/CropDto";
import type { DropPlace } from "./gen/DropPlace";
import type { ExportDto } from "./gen/ExportDto";
import type { FrameDto } from "./gen/FrameDto";
import type { RecentDto } from "./gen/RecentDto";
import type { BatchReport } from "./gen/BatchReport";
import type { RecoveryDto } from "./gen/RecoveryDto";
import type { ModelDto } from "./gen/ModelDto";
import type { ShapeDto } from "./gen/ShapeDto";
import type { TextDto } from "./gen/TextDto";
import type { Tool } from "./gen/Tool";
import type { ToolOptionsDto } from "./gen/ToolOptionsDto";

export type { OpenResult, AlignTo, CanvasEvent, CropDto, DropPlace, ExportDto, FrameDto, RecentDto, ArtboardDto, BatchReport, RecoveryDto, ModelDto, ShapeDto, TextDto, FilterInfoDto, AdjustmentDto, AppStatus, ApiError, AxisDto, BlendInfo, CursorEvent, ImageOp, KeymapDto, LayerDto, LayerPropsDto, PaintOptionsDto, SettingsDto, Snapshot, StyleDto, ThemeChoice, Tool, ToolOptionsDto, TransformDto, ResolvedTheme };

/** Erreur typée côté TS : `code` est stable, `message` est affichable tel quel. */
export class CommandError extends Error {
  constructor(
    public readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

function isApiError(e: unknown): e is ApiError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    if (isApiError(e)) throw new CommandError(e.code, e.message);
    throw new CommandError("unknown", String(e));
  }
}

export const api = {
  status: () => call<AppStatus>("app_status"),
  snapshot: () => call<Snapshot>("app_snapshot"),
  docNew: (name: string | null, width: number, height: number) => call<Snapshot>("doc_new", { name, width, height }),
  docOpen: (paths: string[]) => call<OpenResult>("doc_open", { paths }),
  docSave: (path: string | null) => call<Snapshot>("doc_save", { path }),
  docExport: (path: string, jpegQuality: number | null) => call<void>("doc_export", { path, jpegQuality }),
  docClose: (id: number) => call<Snapshot>("doc_close", { id }),
  docActivate: (id: number) => call<Snapshot>("doc_activate", { id }),
  setCanvas: (rect: CanvasRect) => call<Snapshot>("view_set_canvas", { rect }),
  setCanvasVisible: (visible: boolean) => call<void>("view_set_canvas_visible", { visible }),
  artboardAdd: (x: number, y: number, w: number, h: number, name: string | null) => call<Snapshot>("artboard_add", { x, y, w, h, name }),
  artboardSet: (a: ArtboardDto) => call<Snapshot>("artboard_set", { id: a.id, name: a.name, x: a.x, y: a.y, w: a.w, h: a.h }),
  artboardRemove: (id: number) => call<Snapshot>("artboard_remove", { id }),
  artboardSelect: (id: number | null) => call<Snapshot>("artboard_select", { id }),
  artboardsExport: (path: string, scales: number[], jpegQuality: number | null) => call<string[]>("artboards_export", { path, scales, jpegQuality }),
  nodeDelete: () => call<Snapshot>("node_delete"),
  canvasSnapshot: () => call<ArrayBuffer>("view_canvas_snapshot"),
  zoom: (zoomIn: boolean) => call<Snapshot>("view_zoom", { zoomIn, anchorX: null, anchorY: null }),
  zoomTo: (zoom: number) => call<Snapshot>("view_zoom_to", { zoom }),
  fit: () => call<Snapshot>("view_fit"),
  actualSize: () => call<Snapshot>("view_actual_size"),
  setSettings: (settings: SettingsDto) => call<Snapshot>("view_set_settings", { settings }),
  guideDrag: (axis: AxisDto, position: number) => call<GuideDrag>("guide_drag", { axis, position }),
  guideCommit: (axis: AxisDto, position: number) => call<Snapshot>("guide_commit", { axis, position }),
  guideCancel: () => call<void>("guide_cancel"),
  guideRemove: (id: number) => call<Snapshot>("guide_remove", { id }),
  guidesClear: () => call<Snapshot>("guides_clear"),
  layerSelect: (id: number) => call<Snapshot>("layer_select", { id }),
  layerAdd: () => call<Snapshot>("layer_add"),
  groupAdd: () => call<Snapshot>("group_add"),
  layerSetGroup: (id: number, group: number | null) => call<Snapshot>("layer_set_group", { id, group }),
  layerMoveStep: (id: number, up: boolean) => call<Snapshot>("layer_move_step", { id, up }),
  layerRemove: (id: number) => call<Snapshot>("layer_remove", { id }),
  layerMove: (id: number, to: number) => call<Snapshot>("layer_move", { id, to }),
  layerSetProps: (id: number, props: LayerPropsDto) => call<Snapshot>("layer_set_props", { id, props }),
  layerSetStyles: (id: number, styles: StyleDto[]) => call<Snapshot>("layer_set_styles", { id, styles }),
  layerTransform: (transform: TransformDto) => call<Snapshot>("layer_transform", { transform }),
  adjustmentAdd: (kind: string) => call<Snapshot>("adjustment_add", { kind }),
  adjustmentSetParam: (id: number, param: string, value: number) => call<Snapshot>("adjustment_set_param", { id, param, value }),
  adjustmentSetCurve: (id: number, points: [number, number][]) => call<Snapshot>("adjustment_set_curve", { id, points }),
  adjustmentSetStops: (id: number, stops: [number, string][]) => call<Snapshot>("adjustment_set_stops", { id, stops }),
  adjustmentLoadLut: (id: number, path: string) => call<Snapshot>("adjustment_load_lut", { id, path }),
  adjustmentMatch: (id: number, source: number, reference: number) => call<Snapshot>("adjustment_match", { id, source, reference }),
  filterPreview: (id: string, values: number[]) => call<Snapshot>("filter_preview", { id, values }),
  filterCommit: () => call<Snapshot>("filter_commit"),
  filterCancel: () => call<Snapshot>("filter_cancel"),
  fonts: () => call<string[]>("fonts_list"),
  textSet: (id: number, text: TextDto) => call<Snapshot>("text_set", { id, text }),
  textSetPath: (id: number, shape: number | null) => call<Snapshot>("text_set_path", { id, shape }),
  shapeSetStyle: (id: number, shape: ShapeDto) => call<Snapshot>("shape_set_style", { id, shape }),
  shapeBoolean: (a: number, b: number, op: string) => call<Snapshot>("shape_boolean", { a, b, op }),
  shapeToSelection: (id: number) => call<Snapshot>("shape_to_selection", { id }),
  shapeExportSvg: (id: number, path: string) => call<void>("shape_export_svg", { id, path }),
  layerRasterize: (id: number) => call<Snapshot>("layer_rasterize", { id }),
  svgImport: (path: string) => call<Snapshot>("svg_import", { path }),
  aiSelectSubject: (tolerance: number, model: string | null) => call<Snapshot>("ai_select_subject", { tolerance, model }),
  aiRemoveBackground: (tolerance: number, model: string | null) => call<Snapshot>("ai_remove_background", { tolerance, model }),
  aiInpaint: () => call<Snapshot>("ai_inpaint"),
  aiModels: () => call<ModelDto[]>("ai_models"),
  aiModelImport: (id: string, path: string) => call<ModelDto[]>("ai_model_import", { id, path }),
  aiModelRemove: (id: string) => call<ModelDto[]>("ai_model_remove", { id }),
  recoveryList: () => call<RecoveryDto[]>("recovery_list"),
  recoveryRestore: (file: string) => call<Snapshot>("recovery_restore", { file }),
  recoveryDiscard: (file: string) => call<RecoveryDto[]>("recovery_discard", { file }),
  batchRun: (inputDir: string, outputDir: string, filter: string, values: number[], extension: string, jpegQuality: number) =>
    call<BatchReport>("batch_run", { inputDir, outputDir, filter, values, extension, jpegQuality }),
  imageResize: (width: number, height: number) => call<Snapshot>("image_resize", { width, height }),
  exportScales: (path: string, scales: number[], jpegQuality: number | null) => call<string[]>("export_scales", { path, scales, jpegQuality }),
  compareSet: (on: boolean) => call<Snapshot>("compare_set", { on }),
  scriptRun: (source: string) => call<Snapshot>("script_run", { source }),
  recordStart: () => call<void>("record_start"),
  recordStop: () => call<string>("record_stop"),
  actionsList: () => call<string[]>("actions_list"),
  actionsLoad: (name: string) => call<string>("actions_load", { name }),
  actionsSave: (name: string, script: string) => call<string[]>("actions_save", { name, script }),
  actionsDelete: (name: string) => call<string[]>("actions_delete", { name }),
  folderImages: (dir: string) => call<string[]>("folder_images", { dir }),
  maskAdd: (id: number, reveal: boolean) => call<Snapshot>("mask_add", { id, reveal }),
  maskRemove: (id: number) => call<Snapshot>("mask_remove", { id }),
  maskSetEnabled: (id: number, enabled: boolean) => call<Snapshot>("mask_set_enabled", { id, enabled }),
  undo: () => call<Snapshot>("history_undo"),
  redo: () => call<Snapshot>("history_redo"),
  op: (op: ImageOp) => call<Snapshot>("op_apply", { op }),
  setTool: (tool: Tool) => call<Snapshot>("tool_set", { tool }),
  selectAll: () => call<Snapshot>("select_all"),
  selectNone: () => call<Snapshot>("select_none"),
  selectInvert: () => call<Snapshot>("select_invert"),
  selectFeather: (radius: number) => call<Snapshot>("select_feather", { radius }),
  selectGrow: (radius: number, grow: boolean) => call<Snapshot>("select_grow", { radius, grow }),
  toolFinish: () => call<Snapshot>("tool_finish"),
  toolCancel: () => call<Snapshot>("tool_cancel"),
  setToolOptions: (options: ToolOptionsDto) => call<Snapshot>("tool_options_set", { options }),
  setPaintOptions: (options: PaintOptionsDto) => call<Snapshot>("paint_options_set", { options }),
  setPanModifier: (held: boolean) => call<void>("pan_modifier_set", { held }),
  setTheme: (choice: ThemeChoice, resolved: ResolvedTheme) => call<void>("theme_set", { choice, resolved }),
  textPreview: (id: number, text: TextDto) => call<Snapshot>("text_preview", { id, text }),
  layerPreviewProps: (id: number, props: LayerPropsDto) => call<Snapshot>("layer_preview_props", { id, props }),
  textInsert: (text: string) => call<Snapshot>("text_insert", { text }),
  shapeInsert: (shape: Tool) => call<Snapshot>("shape_insert", { shape }),
  layerNudge: (dx: number, dy: number) => call<Snapshot>("layer_nudge", { dx, dy }),
  layerSetFrame: (frame: FrameDto) => call<Snapshot>("layer_set_frame", { frame }),
  layerAlign: (to: AlignTo) => call<Snapshot>("layer_align", { to }),
  layerDrop: (id: number, target: number, place: DropPlace) => call<Snapshot>("layer_drop", { id, target, place }),
  layerDuplicate: (id: number) => call<Snapshot>("layer_duplicate", { id }),
  layerMergeDown: (id: number) => call<Snapshot>("layer_merge_down", { id }),
  layersFlatten: () => call<Snapshot>("layers_flatten"),
  backgroundAdd: (color: string) => call<Snapshot>("background_add", { color }),
  selectionToLayer: (cut: boolean) => call<Snapshot>("selection_to_layer", { cut }),
  selectionClear: () => call<Snapshot>("selection_clear"),
  selectionFill: (color: string) => call<Snapshot>("selection_fill", { color }),
  selectionToMask: () => call<Snapshot>("selection_to_mask"),
  copy: () => call<Snapshot>("edit_copy"),
  cut: () => call<Snapshot>("edit_cut"),
  paste: () => call<OpenResult>("edit_paste"),
  placeFiles: (paths: string[]) => call<OpenResult>("place_files", { paths }),
  cropSet: (ratio: number | null, angle: number) => call<Snapshot>("crop_set", { ratio, angle }),
  cropApply: () => call<Snapshot>("crop_apply"),
  cropToSelection: () => call<Snapshot>("crop_to_selection"),
  imageRotate: (clockwise: boolean) => call<Snapshot>("image_rotate", { clockwise }),
  imageFlip: (horizontal: boolean) => call<Snapshot>("image_flip", { horizontal }),
  canvasResize: (width: number, height: number, anchor: number) => call<Snapshot>("canvas_resize", { width, height, anchor }),
  retouchPreview: (param: string, value: number) => call<Snapshot>("retouch_preview", { param, value }),
  adjustmentPreview: (id: number, param: string, value: number) => call<Snapshot>("adjustment_preview", { id, param, value }),
  adjustCommit: () => call<Snapshot>("adjust_commit"),
  adjustCancel: () => call<Snapshot>("adjust_cancel"),
  retouchAuto: () => call<Snapshot>("retouch_auto"),
  retouchReset: () => call<Snapshot>("retouch_reset"),
  lookSet: (id: string | null) => call<Snapshot>("look_set", { id }),
  layerThumb: (id: number, side: number) => call<ArrayBuffer>("layer_thumb", { id, side }),
  filterThumb: (id: string, side: number) => call<ArrayBuffer>("filter_thumb", { id, side }),
  lookThumb: (id: string | null, side: number) => call<ArrayBuffer>("look_thumb", { id, side }),
  histogram: () => call<number[]>("histogram"),
  exportEstimate: (options: ExportDto) => call<number>("export_estimate", { options }),
  exportWrite: (options: ExportDto, path: string) => call<number>("export_write", { options, path }),
  hasTransparency: () => call<boolean>("has_transparency"),
  historyGoto: (position: number) => call<Snapshot>("history_goto", { position }),
  recents: () => call<RecentDto[]>("recents_list"),
  recentThumb: (path: string) => call<ArrayBuffer>("recent_thumb", { path }),
  recentsClear: (path: string | null) => call<RecentDto[]>("recents_clear", { path }),
  quit: () => call<void>("app_quit"),
  expertSet: (on: boolean) => call<void>("expert_set", { on }),
  keymap: () => call<KeymapDto>("keymap_get"),
  keymapSet: (action: string, chords: string[]) => call<KeymapDto>("keymap_set", { action, chords }),
  keymapReset: () => call<KeymapDto>("keymap_reset"),
};

export interface Events {
  onState(cb: (s: Snapshot) => void): Promise<UnlistenFn>;
  onCursor(cb: (c: CursorEvent) => void): Promise<UnlistenFn>;
  onGpuError(cb: (message: string) => void): Promise<UnlistenFn>;
  onOpenFailed(cb: (messages: string[]) => void): Promise<UnlistenFn>;
  onQuit(cb: () => void): Promise<UnlistenFn>;
  onDropped(cb: (paths: string[]) => void): Promise<UnlistenFn>;
  onToolError(cb: (e: ApiError) => void): Promise<UnlistenFn>;
  onCanvas(cb: (e: CanvasEvent) => void): Promise<UnlistenFn>;
}

export const events: Events = {
  onState: (cb) => listen<Snapshot>("state:changed", (e) => cb(e.payload)),
  onCursor: (cb) => listen<CursorEvent>("cursor:moved", (e) => cb(e.payload)),
  onGpuError: (cb) => listen<string>("gpu:error", (e) => cb(e.payload)),
  onOpenFailed: (cb) => listen<string[]>("open:failed", (e) => cb(e.payload)),
  onQuit: (cb) => listen("app:quit", () => cb()),
  onDropped: (cb) => listen<string[]>("files:dropped", (e) => cb(e.payload)),
  onToolError: (cb) => listen<ApiError>("tool:error", (e) => cb(e.payload)),
  onCanvas: (cb) => listen<CanvasEvent>("canvas:event", (e) => cb(e.payload)),
};
