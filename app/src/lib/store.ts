import { create } from "zustand";
import { api, errorText, type Board, type Snapshot, type Sound, type Staged, type TrackInfo } from "./api";

export type View = "pads" | "keys" | "market" | "settings";
export type Layer = "Plain" | "Ctrl" | "Alt" | "Shift";

export type Toast = { id: number; kind: "info" | "error" | "board" | "mic" | "ok" | "queue"; text: string };

export type Editor =
  | { mode: "edit"; soundId: string }
  | {
      mode: "import";
      path: string;
      tracks: TrackInfo[];
      track: number | null;
      staged: Staged | null;
      loading: boolean;
      error: string | null;
      /** Bind this key on the live board once saved (file dropped onto a key). */
      bindKey: string | null;
    };

type Store = {
  snap: Snapshot | null;
  view: View;
  layer: Layer;
  levels: { mic: number; call: number; monitor: number };
  playing: Record<string, number>;
  toasts: Toast[];
  editor: Editor | null;
  queue: { path: string; bindKey: string | null }[];
  setupOpen: boolean;
  refresh: () => Promise<void>;
  setView: (v: View) => void;
  setLayer: (l: Layer) => void;
  toast: (kind: Toast["kind"], text: string) => void;
  dismiss: (id: number) => void;
  setEditor: (e: Editor | null) => void;
  setSetupOpen: (v: boolean) => void;
  importFiles: (paths: string[], bindKey?: string | null) => void;
  nextImport: () => void;
};

/** Stable fallbacks for selectors: a new [] per read makes zustand re-render forever. */
export const NO_SOUNDS: Sound[] = [];
export const NO_BOARDS: Board[] = [];

let toastId = 0;
/** The setup guide opens by itself once per session at most. */
let setupOffered = false;

export const useApp = create<Store>((set, get) => ({
  snap: null,
  view: "pads",
  layer: "Alt",
  levels: { mic: 0, call: 0, monitor: 0 },
  playing: {},
  toasts: [],
  editor: null,
  queue: [],
  setupOpen: false,
  refresh: async () => {
    try {
      const snap = await api.state();
      set({ snap });
      if (!snap.settings.setup_done && !setupOffered) {
        setupOffered = true;
        set({ setupOpen: true });
      }
    } catch (e) {
      get().toast("error", errorText(e));
    }
  },
  setView: (view) => set({ view }),
  setLayer: (layer) => set({ layer }),
  toast: (kind, text) => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, kind, text }] }));
    setTimeout(() => get().dismiss(id), kind === "error" ? 6000 : 3200);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  setEditor: (editor) => {
    set({ editor });
    if (!editor) {
      api.stopPreview().catch(() => {});
      // Several files dropped at once: open the next one.
      setTimeout(() => get().nextImport(), 0);
    }
  },
  setSetupOpen: (setupOpen) => set({ setupOpen }),
  importFiles: (paths, bindKey = null) => {
    set((s) => ({ queue: [...s.queue, ...paths.map((path, i) => ({ path, bindKey: i === 0 ? bindKey : null }))] }));
    if (!get().editor) get().nextImport();
  },
  nextImport: () => {
    const [first, ...rest] = get().queue;
    if (!first || get().editor) return;
    set({ queue: rest });
    openImport(first.path, first.bindKey);
  },
}));

/** Probes a file, then loads its first audio track into the trim editor. */
async function openImport(path: string, bindKey: string | null) {
  const { setEditor } = useApp.getState();
  setEditor({ mode: "import", path, tracks: [], track: null, staged: null, loading: true, error: null, bindKey });
  try {
    const tracks = await api.importProbe(path);
    const track = tracks[0];
    patchImport({ tracks, track: track.id });
    await loadTrack(track.id);
  } catch (e) {
    patchImport({ loading: false, error: errorText(e) });
  }
}

export async function loadTrack(track: number) {
  const ed = useApp.getState().editor;
  if (!ed || ed.mode !== "import") return;
  patchImport({ track, loading: true, error: null });
  const info = ed.tracks.find((t) => t.id === track) ?? null;
  try {
    const staged = await api.importLoad(ed.path, track, info?.name ?? null, ed.tracks.length > 1);
    const cur = useApp.getState().editor;
    if (cur?.mode === "import" && cur.track === track) patchImport({ staged, loading: false });
  } catch (e) {
    patchImport({ loading: false, error: errorText(e) });
  }
}

function patchImport(p: Partial<Extract<Editor, { mode: "import" }>>) {
  const ed = useApp.getState().editor;
  if (ed?.mode === "import") useApp.setState({ editor: { ...ed, ...p } });
}

// ---- selectors ---------------------------------------------------------------------------

export const useSnap = () => useApp((s) => s.snap);

/** 1-based place in the push-to-talk queue, or 0 when the sound isn't waiting. */
export const useQueuePos = (id: string | undefined) =>
  useApp((s) => (id ? (s.snap?.queued?.indexOf(id) ?? -1) + 1 : 0));

export function useLiveBoard(): Board | null {
  return useApp((s) => s.snap?.boards.find((b) => b.id === s.snap?.live) ?? s.snap?.boards[0] ?? null);
}

export function useSoundMap(): Map<string, Sound> {
  const sounds = useApp((s) => s.snap?.sounds);
  return soundMapCache(sounds);
}

let lastSounds: Sound[] | undefined;
let lastMap = new Map<string, Sound>();
function soundMapCache(sounds: Sound[] | undefined) {
  if (sounds !== lastSounds) {
    lastSounds = sounds;
    lastMap = new Map((sounds ?? []).map((s) => [s.id, s]));
  }
  return lastMap;
}

/** Runs an API call, turning failures into an error toast. */
export async function attempt<T>(p: Promise<T>): Promise<T | undefined> {
  try {
    return await p;
  } catch (e) {
    useApp.getState().toast("error", errorText(e));
    return undefined;
  }
}
