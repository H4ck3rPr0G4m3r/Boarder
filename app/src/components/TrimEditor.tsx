import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { CircleNotch, FilmStrip, Play, Stop, Trash, Waveform as WaveIcon, X } from "@phosphor-icons/react";
import { api, errorText } from "../lib/api";
import { stamp, pct } from "../lib/format";
import { attempt, loadTrack, useApp, useLiveBoard, type Editor } from "../lib/store";
import { Button, IconButton, Kbd, Modal, Slider, TextInput, Toggle } from "./ui";

/** Trim, name and level a sound: for new imports and for editing library sounds. */
export function TrimEditor() {
  const editor = useApp((s) => s.editor);
  if (!editor) return null;
  return <Inner key={editor.mode === "edit" ? editor.soundId : editor.path} editor={editor} />;
}

function Inner({ editor }: { editor: Editor }) {
  const setEditor = useApp((s) => s.setEditor);
  const board = useLiveBoard();
  const sound = useApp((s) => (editor.mode === "edit" ? s.snap?.sounds.find((x) => x.id === editor.soundId) : undefined));
  const close = useCallback(() => setEditor(null), [setEditor]);

  const staged = editor.mode === "import" ? editor.staged : null;
  const duration = editor.mode === "edit" ? (sound?.duration ?? 0) : (staged?.duration ?? 0);

  const [peaks, setPeaks] = useState<number[] | null>(null);
  const [name, setName] = useState("");
  const nameEdited = useRef(false);
  const [range, setRange] = useState<[number, number]>([0, 0]);
  const [volume, setVolume] = useState(1);
  const [normalize, setNormalize] = useState(true);
  const [saving, setSaving] = useState(false);
  const [previewing, setPreviewing] = useState(false);
  const progress = useApp((s) => s.playing.preview);

  // Initial values.
  useEffect(() => {
    if (editor.mode === "edit" && sound) {
      setName(sound.name);
      setRange([sound.start, sound.end]);
      setVolume(sound.volume);
      setNormalize(sound.normalize);
      api.soundPeaks(sound.id, 1600).then(setPeaks, (e) => useApp.getState().toast("error", errorText(e)));
    }
  }, [editor.mode === "edit" ? editor.soundId : null]);
  useEffect(() => {
    if (staged) {
      setPeaks(staged.peaks);
      setRange([0, staged.duration]);
      if (!nameEdited.current) setName(staged.name);
    }
  }, [staged?.id]);

  // Preview finished.
  const sawProgress = useRef(false);
  useEffect(() => {
    if (!previewing) return;
    if (progress !== undefined) sawProgress.current = true;
    else if (sawProgress.current) setPreviewing(false);
  }, [progress, previewing]);

  const preview = async () => {
    if (previewing) {
      setPreviewing(false);
      api.stopPreview();
      return;
    }
    sawProgress.current = false;
    setPreviewing(true);
    const [a, b] = range;
    const r =
      editor.mode === "edit"
        ? await attempt(api.previewSound(editor.soundId, { start: a, end: b, volume, normalize }))
        : staged
          ? await attempt(api.importPreview(staged.id, a, b, volume, normalize))
          : undefined;
    if (r === undefined) setPreviewing(false);
  };

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (e.code === "Space" && !(e.target instanceof HTMLInputElement)) {
        e.preventDefault();
        preview();
      }
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  });

  const save = async () => {
    if (!name.trim()) return;
    setSaving(true);
    const [start, end] = range;
    if (editor.mode === "edit") {
      const ok = await attempt(api.soundUpdate({ id: editor.soundId, name, start, end, volume, normalize }));
      setSaving(false);
      if (ok) close();
    } else if (staged) {
      const s = await attempt(
        api.importCommit({ id: staged.id, name, start, end, volume, normalize, board: board?.id ?? null, key: editor.bindKey }),
      );
      setSaving(false);
      if (s) {
        useApp.getState().toast("ok", `${s.name} added to ${board?.name ?? "your library"}`);
        close();
      }
    }
  };

  const loading = editor.mode === "import" && editor.loading;
  const error = editor.mode === "import" ? editor.error : null;
  const fileName = editor.mode === "import" ? editor.path.split(/[\\/]/).pop() : null;
  const playhead = previewing && progress !== undefined ? range[0] + (range[1] - range[0]) * progress : null;

  return (
    <Modal label={editor.mode === "edit" ? "Edit sound" : "Import sound"} onClose={close} className="w-[760px] max-w-[calc(100vw-48px)]">
      <div className="flex items-center gap-3 border-b border-line px-5 py-4">
        <span className="grid size-8 place-items-center rounded-ctl bg-raised text-accent">
          <WaveIcon size={17} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="text-[15px] font-semibold">{editor.mode === "edit" ? "Edit sound" : "New sound"}</h2>
          <p className="truncate text-[12px] text-faint">
            {editor.mode === "edit" ? "Changes apply everywhere this sound is used." : fileName}
          </p>
        </div>
        <IconButton label="Close" onClick={close}>
          <X size={15} />
        </IconButton>
      </div>

      <div className="px-5 py-5">
        {editor.mode === "import" && editor.tracks.length > 1 && (
          <div className="mb-4">
            <div className="mb-2 flex items-center gap-1.5 text-[12px] text-muted">
              <FilmStrip size={14} />
              This file has {editor.tracks.length} audio tracks. Pick the one you want:
            </div>
            <div className="flex flex-wrap gap-1.5">
              {editor.tracks.map((t) => (
                <button
                  key={t.id}
                  onClick={() => editor.track !== t.id && loadTrack(t.id)}
                  className={`h-8 rounded-ctl border px-3 transition-colors ${
                    editor.track === t.id ? "border-accent bg-[#ff7a4514] text-fg" : "border-line-strong bg-raised text-muted hover:bg-hover hover:text-fg"
                  }`}
                >
                  {t.name}
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="relative">
          {error ? (
            <div className="grid h-[148px] place-items-center rounded-card border border-bad/30 bg-[#ff5a5f0d] px-6 text-center text-bad">
              Couldn't read this file: {error}
            </div>
          ) : loading || !peaks ? (
            <div className="grid h-[148px] place-items-center rounded-card border border-line bg-bg text-muted">
              <span className="flex items-center gap-2">
                <CircleNotch size={16} className="animate-spin" />
                Decoding audio…
              </span>
            </div>
          ) : (
            <Waveform peaks={peaks} duration={duration} range={range} onRange={setRange} playhead={playhead} />
          )}
        </div>

        <div className="mt-2.5 flex items-center gap-5 font-mono text-[12px] text-muted tabular">
          <span>
            <span className="text-faint">Start </span>
            {stamp(range[0])}
          </span>
          <span>
            <span className="text-faint">End </span>
            {stamp(range[1])}
          </span>
          <span>
            <span className="text-faint">Length </span>
            <span className="text-fg">{stamp(Math.max(0, range[1] - range[0]))}s</span>
          </span>
          <span className="flex-1" />
          <button
            onClick={() => setRange([0, duration])}
            disabled={range[0] === 0 && range[1] === duration}
            className="font-sans text-[12px] text-faint hover:text-fg disabled:opacity-0"
          >
            Reset trim
          </button>
        </div>

        <div className="mt-5 grid grid-cols-[1fr_auto] items-end gap-x-6 gap-y-4">
          <label className="flex flex-col gap-1.5">
            <span className="text-[12px] text-muted">Name</span>
            <TextInput value={name} maxLength={48} onChange={(e) => {
                nameEdited.current = true;
                setName(e.target.value);
              }} onKeyDown={(e) => e.key === "Enter" && save()} />
          </label>
          <Button onClick={preview} disabled={loading || !!error || !peaks} className="w-28">
            {previewing ? <Stop size={14} weight="fill" className="text-accent" /> : <Play size={14} weight="fill" />}
            {previewing ? "Stop" : "Preview"}
            <span className="ml-1 opacity-70">
              <Kbd combo="Space" small />
            </span>
          </Button>

          <div className="flex items-center gap-6">
            <div className="flex items-center gap-3">
              <span className="text-[12px] text-muted">Volume</span>
              <Slider label="Volume" value={volume} max={2} onChange={setVolume} className="w-40" />
              <span className="w-10 font-mono text-[12px] text-muted tabular">{pct(volume)}</span>
            </div>
            <label className="flex items-center gap-2.5" title="Brings quiet and loud sounds to a similar level">
              <Toggle label="Level automatically" checked={normalize} onChange={setNormalize} />
              <span className="text-[12px] text-muted">Level automatically</span>
            </label>
          </div>
        </div>
      </div>

      <div className="flex items-center gap-2 border-t border-line px-5 py-4">
        {editor.mode === "edit" && sound && (
          <Button
            variant="danger"
            onClick={async () => {
              await attempt(api.soundDelete(sound.id));
              close();
            }}
          >
            <Trash size={14} />
            Delete sound
          </Button>
        )}
        {editor.mode === "import" && editor.bindKey && (
          <span className="flex items-center gap-2 text-muted">
            Will go on <Kbd combo={editor.bindKey} small />
          </span>
        )}
        <span className="flex-1" />
        <Button variant="ghost" onClick={close}>
          Cancel
        </Button>
        <Button variant="primary" onClick={save} disabled={saving || loading || !!error || !peaks || !name.trim()}>
          {saving && <CircleNotch size={14} className="animate-spin" />}
          {editor.mode === "edit" ? "Save" : `Add to ${board?.name ?? "board"}`}
        </Button>
      </div>
    </Modal>
  );
}

const MIN_LEN = 0.05;

function Waveform({
  peaks,
  duration,
  range,
  onRange,
  playhead,
}: {
  peaks: number[];
  duration: number;
  range: [number, number];
  onRange: (r: [number, number]) => void;
  playhead: number | null;
}) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(700);
  const H = 148;

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setWidth(Math.floor(e.contentRect.width)));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const c = canvas.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = width * dpr;
    c.height = H * dpr;
    const g = c.getContext("2d")!;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, width, H);
    const mid = H / 2;
    const bar = 2;
    const step = 3;
    const a = (range[0] / duration) * width;
    const b = (range[1] / duration) * width;
    for (let x = 0; x < width; x += step) {
      const i0 = Math.floor((x / width) * peaks.length);
      const i1 = Math.max(i0 + 1, Math.floor(((x + step) / width) * peaks.length));
      let p = 0;
      for (let i = i0; i < i1 && i < peaks.length; i++) p = Math.max(p, peaks[i]);
      const h = Math.max(1, (p / 255) * (H / 2 - 10));
      const inside = x + bar >= a && x <= b;
      g.fillStyle = inside ? "#e6e7ea" : "#3a3c43";
      g.fillRect(x, mid - h, bar, h * 2);
    }
  }, [peaks, width, range, duration]);

  const toTime = (clientX: number) => {
    const r = box.current!.getBoundingClientRect();
    return Math.max(0, Math.min(duration, ((clientX - r.left) / r.width) * duration));
  };

  const drag = (which: 0 | 1) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const t = toTime(ev.clientX);
      onRange(which === 0 ? [Math.min(t, range[1] - MIN_LEN), range[1]] : [range[0], Math.max(t, range[0] + MIN_LEN)]);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  // Clicking the wave moves the nearer handle there.
  const jump = (e: React.PointerEvent) => {
    const t = toTime(e.clientX);
    const which: 0 | 1 = Math.abs(t - range[0]) < Math.abs(t - range[1]) ? 0 : 1;
    onRange(which === 0 ? [Math.min(t, range[1] - MIN_LEN), range[1]] : [range[0], Math.max(t, range[0] + MIN_LEN)]);
    drag(which)(e);
  };

  // Key repeat can outrun re-renders: nudge from the latest value, not the rendered one.
  const latest = useRef(range);
  latest.current = range;
  const nudge = (which: 0 | 1) => (e: React.KeyboardEvent) => {
    const d = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (!d) return;
    e.preventDefault();
    const amt = d * (e.shiftKey ? 0.1 : 0.01);
    const [a, b] = latest.current;
    const next: [number, number] =
      which === 0 ? [Math.max(0, Math.min(a + amt, b - MIN_LEN)), b] : [a, Math.min(duration, Math.max(b + amt, a + MIN_LEN))];
    latest.current = next;
    onRange(next);
  };

  const pos = (t: number) => `${(t / duration) * 100}%`;
  return (
    <div ref={box} className="relative h-[148px] cursor-text overflow-hidden rounded-card border border-line bg-bg" onPointerDown={jump}>
      <canvas ref={canvas} style={{ width, height: H }} className="block" />
      <div className="pointer-events-none absolute inset-y-0 bg-[#ff7a450b]" style={{ left: pos(range[0]), right: `calc(100% - ${pos(range[1])})` }} />
      {playhead !== null && <div className="pointer-events-none absolute inset-y-0 w-px bg-accent" style={{ left: pos(playhead) }} />}
      {([0, 1] as const).map((w) => (
        <div
          key={w}
          role="slider"
          tabIndex={0}
          aria-label={w === 0 ? "Trim start" : "Trim end"}
          aria-valuemin={0}
          aria-valuemax={duration}
          aria-valuenow={range[w]}
          onPointerDown={drag(w)}
          onKeyDown={nudge(w)}
          className="group absolute inset-y-0 z-10 w-3 -translate-x-1/2 cursor-ew-resize outline-none"
          style={{ left: pos(range[w]) }}
        >
          <span className="absolute inset-y-0 left-1/2 w-[2px] -translate-x-1/2 bg-accent" />
          <span
            className={`absolute top-0 left-1/2 h-5 w-2.5 -translate-x-1/2 rounded-b-[3px] bg-accent transition-transform group-hover:scale-110 group-focus-visible:scale-125`}
          />
        </div>
      ))}
    </div>
  );
}
