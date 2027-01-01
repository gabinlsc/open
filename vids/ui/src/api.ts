/** Les commandes du moteur, avec leurs types. Une erreur arrive toujours sous la forme `CommandError`. */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Quiet } from "./gen/Quiet";
import type { QuietSettings } from "./gen/QuietSettings";
import type { ApiError } from "./gen/ApiError";
import type { AppStatus } from "./gen/AppStatus";
import type { Backstage } from "./gen/Backstage";
import type { CanvasEvent } from "./gen/CanvasEvent";
import type { CanvasRect } from "./gen/CanvasRect";
import type { Catalog } from "./gen/Catalog";
import type { Done } from "./gen/Done";
import type { ExportSettings } from "./gen/ExportSettings";
import type { Imported } from "./gen/Imported";
import type { JobDto } from "./gen/JobDto";
import type { Mode } from "./gen/Mode";
import type { Left } from "./gen/Left";
import type { Op } from "./gen/Op";
import type { Overlay } from "./gen/Overlay";
import type { RecentDto } from "./gen/RecentDto";
import type { RecoveryDto } from "./gen/RecoveryDto";
import type { ResolvedTheme } from "./gen/ResolvedTheme";
import type { Sketch } from "./gen/Sketch";
import type { Snapshot } from "./gen/Snapshot";
import type { ThemeChoice } from "./gen/ThemeChoice";
import type { Tick } from "./gen/Tick";
import type { VoiceState } from "./gen/VoiceState";
import type { Which } from "./gen/Which";

export type { AppStatus, Backstage, CanvasEvent, Catalog, ExportSettings, JobDto, Op, Overlay, RecentDto, RecoveryDto, ResolvedTheme, Snapshot, ThemeChoice, Tick, Which };

export class CommandError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    const err = e as Partial<ApiError> | string;
    throw typeof err === "object" && err?.message ? new CommandError(err.code ?? "", err.message) : new CommandError("", String(err));
  }
}

export const api = {
  status: () => call<AppStatus>("app_status"),
  quit: () => call<void>("app_quit"),
  theme: (theme: ThemeChoice, resolved: ResolvedTheme) => call<void>("theme_set", { theme, resolved }),
  prefs: (p: { expert?: boolean; hardware?: boolean; quality?: number; volume?: number; proxies?: boolean }) => call<void>("prefs_set", p),
  prefsUi: (key: string, value: unknown) => call<void>("prefs_ui", { key, value: value ?? null }),
  catalog: () => call<Catalog>("catalog"),
  encoders: () => call<[string, string][]>("export_hardware"),
  fonts: () => call<string[]>("fonts_list"),

  mics: () => call<string[]>("mic_list"),
  transcribe: (language: string | null) => call<number | null>("transcribe", { language }),
  taskStop: () => call<void>("task_stop"),
  /** Rien : arrêté en route. */
  silences: (settings: QuietSettings) => call<Quiet | null>("silences", { settings }),
  scenes: (ids: number[], keen: number) => call<number[] | null>("scenes", { ids, keen }),
  picsEdit: (clip: number | null, t: number) => call<string>("pics_edit", { clip, t }),
  picsOpen: (file: string, program: string | null = null) => call<boolean>("pics_open", { file, program }),
  captionsImport: (path: string) => call<number>("captions_import", { path }),
  montageImport: (path: string) => call<Snapshot>("montage_import", { path }),
  /** Sans chemin : dit seulement ce qui ne passera pas. */
  montageExport: (format: string, path: string | null) => call<Left[]>("montage_export", { format, path }),
  captionsExport: (path: string) => call<void>("captions_export", { path }),
  voiceStart: (mic: string | null, at: number, heard: boolean) => call<void>("voice_start", { mic, at: Math.round(at), heard }),
  voiceState: () => call<VoiceState>("voice_state"),
  voiceStop: (keep: boolean) => call<number[]>("voice_stop", { keep }),
  /** Niveau obtenu, en LUFS, et crête en dB. */
  levelOutput: (target: number) => call<[number, number]>("level_output", { target }),
  levelClips: (ids: number[], target: number) => call<number>("level_clips", { ids, target }),

  state: () => call<Snapshot>("project_state"),
  newProject: (name: string) => call<Snapshot>("project_new", { name }),
  open: (path: string) => call<Snapshot>("project_open", { path }),
  save: (path: string | null) => call<Snapshot>("project_save", { path }),
  recents: () => call<RecentDto[]>("recents_list"),
  recentThumb: (path: string) => call<ArrayBuffer>("recent_thumb", { path }),
  recentsClear: () => call<void>("recents_clear"),
  recoveryList: () => call<RecoveryDto[]>("recovery_list"),
  recoveryRestore: (file: string) => call<Snapshot>("recovery_restore", { file }),
  recoveryDiscard: (file: string) => call<void>("recovery_discard", { file }),

  importFiles: (paths: string[], mode: Mode | null, at: number, bin: number | null = null) => call<Imported>("media_import", { paths, mode, at, bin }),
  relink: (id: number, path: string) => call<number>("media_relink", { id, path }),
  find: (folder: string) => call<number>("media_find", { folder }),
  wave: (id: number) => call<ArrayBuffer>("media_wave", { id }),
  thumbs: (id: number, times: number[], height: number) => call<ArrayBuffer>("media_thumbs", { id, times, height }),

  align: (ids: number[]) => call<(number | null)[]>("media_align", { ids }),
  backstage: () => call<Backstage>("backstage"),
  light: (ids: number[]) => call<void>("light_make", { ids }),
  render: (a: number, b: number, all: boolean) => call<number>("render_start", { a, b, all }),
  renderStop: () => call<void>("render_stop"),
  cacheSize: () => call<number>("cache_size"),
  cacheClear: () => call<void>("cache_clear"),

  apply: (op: Op) => call<Done>("edit_apply", { op }),
  preview: (op: Op, quiet = false) => call<Sketch | null>("edit_preview", { op, quiet }),
  cancel: () => call<void>("edit_cancel"),
  undo: () => call<string | null>("history_undo"),
  redo: () => call<string | null>("history_redo"),
  historyGo: (at: number) => call<void>("history_go", { at }),

  play: (monitor: Which, speed: number) => call<void>("play", { monitor, speed }),
  pause: () => call<void>("pause"),
  seek: (monitor: Which, t: number) => call<void>("seek", { monitor, t }),
  loop: (monitor: Which, range: [number, number] | null) => call<void>("loop_set", { monitor, range }),
  source: (id: number | null) => call<void>("source_open", { id }),

  view: (monitor: Which, rect: CanvasRect, dpr: number) => call<void>("view_set", { monitor, rect, dpr }),
  visible: (visible: boolean) => call<void>("view_visible", { visible }),
  snapshot: (monitor: Which) => call<ArrayBuffer>("view_snapshot", { monitor }),
  shot: (monitor: Which, width: number) => call<ArrayBuffer>("view_shot", { monitor, width }),
  zoom: (monitor: Which, scale: number | null) => call<void>("view_zoom", { monitor, scale }),
  overlay: (overlay: Overlay) => call<void>("view_overlay", { overlay }),

  export: (settings: ExportSettings, sequence: number | null = null) => call<number>("export_start", { settings, sequence }),
  exportCancel: (id: number) => call<void>("export_cancel", { id }),
  exports: () => call<JobDto[]>("export_list"),
  estimate: (settings: ExportSettings, length: number) => call<number>("export_estimate", { settings, length }),
  exists: (path: string) => call<boolean>("file_exists", { path }),
  reveal: (path: string) => call<void>("reveal", { path }),
};

const on =
  <T>(name: string) =>
  (f: (payload: T) => void): Promise<UnlistenFn> =>
    listen<T>(name, (e) => f(e.payload));

/** Analyse en cours : ce qu'elle cherche, et où elle en est. */
export interface Task {
  what: "speech" | "silences" | "scenes";
  done: number;
}

export const events = {
  state: on<Snapshot>("state:changed"),
  tick: on<Tick>("play:tick"),
  importing: on<{ done: number; total: number }>("import:progress"),
  exports: on<JobDto[]>("export:changed"),
  task: on<Task | null>("task:changed"),
  touched: on<number[]>("media:touched"),
  backstage: on<Backstage>("backstage:changed"),
  gpuError: on<string | null>("gpu:error"),
  dropped: on<string[]>("files:dropped"),
  canvas: on<CanvasEvent>("canvas:event"),
  pick: on<{ u: number; v: number }>("canvas:pick"),
  toolError: on<ApiError>("tool:error"),
  openFailed: on<[string, string][]>("open:failed"),
  quit: on<null>("app:quit"),
};
