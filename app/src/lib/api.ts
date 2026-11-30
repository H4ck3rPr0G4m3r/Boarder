import { invoke } from "@tauri-apps/api/core";

export type DevState = "off" | "ok" | "error";
export type DeviceStatus = { state: DevState; name: string | null; error: string | null };
export type Status = { mic: DeviceStatus; call: DeviceStatus; monitor: DeviceStatus };

export type Routing = {
  mic: string | null;
  mic_enabled: boolean;
  call: string | null;
  monitor: string | null;
  monitor_enabled: boolean;
};

export type GlobalKeys = {
  stop_all: string | null;
  next_board: string | null;
  prev_board: string | null;
  mic_mute: string | null;
};

export type PttMode = "press" | "gate" | "queue";

export type Settings = {
  routing: Routing;
  mic_volume: number;
  call_volume: number;
  monitor_volume: number;
  keys: GlobalKeys;
  ptt_enabled: boolean;
  /** "press": Boarder presses your PTT key while a sound plays (Discord).
   *  "gate": voice app on open mic; Boarder passes your mic only while you hold the key.
   *  "queue": voice app keeps its own PTT; a sound key queues the sound and your next
   *  press of the PTT key plays it. */
  ptt_mode: PttMode;
  ptt_key: string | null;
  freesound_key: string | null;
  start_with_windows: boolean;
  board_cue: boolean;
  setup_done: boolean;
};

export type Source = { kind: string; url: string | null; author: string | null; license: string | null };

export type Sound = {
  id: string;
  name: string;
  file: string;
  duration: number;
  start: number;
  end: number;
  volume: number;
  normalize: boolean;
  norm_db: number;
  source: Source;
  added: number;
};

export type Board = { id: string; name: string; pads: string[]; keys: Record<string, string>; games: string[] };

export type Snapshot = {
  settings: Settings;
  sounds: Sound[];
  boards: Board[];
  live: string;
  status: Status;
  conflicts: string[];
  micMuted: boolean;
  /** Queue mode: sound ids waiting for the next push-to-talk press, oldest first. */
  queued: string[];
  builtinFreesound: boolean;
  version: string;
};

export type DeviceInfo = { id: string; name: string };
export type DeviceList = {
  inputs: DeviceInfo[];
  outputs: DeviceInfo[];
  default_input: string | null;
  default_output: string | null;
};

export type TrackInfo = { id: number; name: string; channels: number; rate: number; duration: number };
export type Staged = { id: string; name: string; duration: number; peaks: number[] };

export type MarketItem = {
  source: "myinstants" | "freesound";
  id: string;
  title: string;
  audio_url: string;
  page_url: string | null;
  duration: number | null;
  author: string | null;
  license: string | null;
};
export type MarketResults = {
  items: MarketItem[];
  errors: { source: string; message: string; needs_key: boolean }[];
  has_more: boolean;
};

export type RunningApp = { exe: string; title: string };

export const api = {
  state: () => invoke<Snapshot>("get_state"),
  devices: () => invoke<DeviceList>("list_devices"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  setMicMuted: (muted: boolean) => invoke<void>("set_mic_muted", { muted }),

  play: (id: string) => invoke<void>("play", { id }),
  stop: (id: string) => invoke<void>("stop", { id }),
  stopAll: () => invoke<void>("stop_all"),
  stopPreview: () => invoke<void>("stop_preview"),
  previewSound: (id: string, opts: { start?: number; end?: number; volume?: number; normalize?: boolean } = {}) =>
    invoke<void>("preview_sound", { id, ...opts }),

  boardCreate: (name: string) => invoke<string>("board_create", { name }),
  boardRename: (id: string, name: string) => invoke<void>("board_rename", { id, name }),
  boardDelete: (id: string) => invoke<void>("board_delete", { id }),
  boardActivate: (id: string) => invoke<void>("board_activate", { id }),
  boardSetGames: (id: string, games: string[]) => invoke<void>("board_set_games", { id, games }),
  boardSetPads: (id: string, pads: string[]) => invoke<void>("board_set_pads", { id, pads }),
  boardAddPads: (id: string, sounds: string[]) => invoke<void>("board_add_pads", { id, sounds }),
  boardRemovePad: (id: string, sound: string) => invoke<void>("board_remove_pad", { id, sound }),
  bind: (id: string, combo: string, sound: string | null) => invoke<void>("board_bind", { id, combo, sound }),

  soundUpdate: (patch: Partial<Sound> & { id: string }) => invoke<Sound>("sound_update", { patch }),
  soundDelete: (id: string) => invoke<void>("sound_delete", { id }),
  soundPeaks: (id: string, buckets: number) => invoke<number[]>("sound_peaks", { id, buckets }),

  importProbe: (path: string) => invoke<TrackInfo[]>("import_probe", { path }),
  importLoad: (path: string, track: number | null, trackName: string | null, multi: boolean) =>
    invoke<Staged>("import_load", { path, track, trackName, multi }),
  importPreview: (id: string, start: number, end: number, volume: number, normalize: boolean) =>
    invoke<void>("import_preview", { id, start, end, volume, normalize }),
  importCommit: (req: {
    id: string;
    name: string;
    start: number;
    end: number;
    volume: number;
    normalize: boolean;
    board: string | null;
    key: string | null;
  }) => invoke<Sound>("import_commit", { req }),

  marketSearch: (query: string, page = 1) => invoke<MarketResults>("market_search", { query, page }),
  marketPreview: (item: MarketItem) => invoke<number>("market_preview", { item }),
  marketAdd: (item: MarketItem, board: string | null) => invoke<Sound>("market_add", { item, board }),

  testCue: () => invoke<void>("test_cue"),
  captureSideButton: () => invoke<string | null>("capture_side_button"),
  cancelCapture: () => invoke<void>("cancel_capture"),
  runningApps: () => invoke<RunningApp[]>("list_running_apps"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openSoundsFolder: () => invoke<void>("open_sounds_folder"),
};

export const errorText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
