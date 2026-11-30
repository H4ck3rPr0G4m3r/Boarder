import { useEffect, useMemo, useRef, useState } from "react";
import { MagnifyingGlass, PencilSimple, Play, Swap, Warning, X } from "@phosphor-icons/react";
import { api, type Board, type Sound } from "../lib/api";
import { beginDrag, useDrag } from "../lib/drag";
import { dur } from "../lib/format";
import { MAIN_ROWS, bindableName, comboFor, layerOf, useKeyLabels, type KeyDef } from "../lib/keys";
import { NO_SOUNDS, attempt, useApp, useLiveBoard, useQueuePos, useSoundMap, type Layer } from "../lib/store";
import { BoardHeader } from "./PadsView";
import { GameLinkDialog } from "./GameLinkDialog";
import { SoundChooser } from "./SoundChooser";
import { useContextMenu } from "./ui";

const LAYERS: Layer[] = ["Plain", "Ctrl", "Alt", "Shift"];

/** A cap on the drawn keyboard. `w` in key units. */
type Cap = { def?: KeyDef; w: number; h?: number; label?: string; mod?: Layer; gap?: boolean };

function rowsFor(fn24: boolean): Cap[][] {
  const fkeys = (from: number) => [0, 1, 2, 3].map((i) => ({ def: { code: `F${from + i}` }, w: 1 }));
  const base = fn24 ? 12 : 0;
  const [r1, r2, r3, r4] = MAIN_ROWS.map((r) => r.map((def) => ({ def, w: 1 }) as Cap));
  return [
    [{ w: 1, label: "Esc" }, { w: 1, gap: true }, ...fkeys(base + 1), { w: 0.5, gap: true }, ...fkeys(base + 5), { w: 0.5, gap: true }, ...fkeys(base + 9)],
    [...r1, { w: 2, label: "Backspace" }],
    [{ w: 1.5, label: "Tab" }, ...r2, { w: 1.5, label: "Enter" }],
    [{ w: 1.75, label: "Caps" }, ...r3, { w: 1.25, label: "" }],
    [{ w: 1.25, label: "Shift", mod: "Shift" }, ...r4, { w: 2.75, label: "Shift", mod: "Shift" }],
    [
      { w: 1.25, label: "Ctrl", mod: "Ctrl" },
      { w: 1.25, label: "Win" },
      { w: 1.25, label: "Alt", mod: "Alt" },
      { w: 6.25, label: "" },
      { w: 1.25, label: "AltGr" },
      { w: 1.25, label: "Win" },
      { w: 1.25, label: "Menu" },
      { w: 1.25, label: "Ctrl", mod: "Ctrl" },
    ],
  ];
}

/** Numpad on a 4 x 5 grid: [col, row, w, h]. */
const PAD_LAYOUT: { cap: Cap; at: [number, number, number, number] }[] = [
  { cap: { w: 1, label: "Num" }, at: [0, 0, 1, 1] },
  { cap: { w: 1, def: { code: "NumpadDivide", fixed: "NumDivide" }, label: "/" }, at: [1, 0, 1, 1] },
  { cap: { w: 1, def: { code: "NumpadMultiply", fixed: "NumMultiply" }, label: "*" }, at: [2, 0, 1, 1] },
  { cap: { w: 1, def: { code: "NumpadSubtract", fixed: "NumSubtract" }, label: "-" }, at: [3, 0, 1, 1] },
  ...[7, 8, 9, 4, 5, 6, 1, 2, 3].map((n, i) => ({
    cap: { w: 1, def: { code: `Numpad${n}`, fixed: `Num${n}` }, label: String(n) } as Cap,
    at: [i % 3, 1 + Math.floor(i / 3), 1, 1] as [number, number, number, number],
  })),
  { cap: { w: 1, def: { code: "NumpadAdd", fixed: "NumAdd" }, label: "+" }, at: [3, 1, 1, 2] },
  { cap: { w: 1, label: "Enter" }, at: [3, 3, 1, 2] },
  { cap: { w: 2, def: { code: "Numpad0", fixed: "Num0" }, label: "0" }, at: [0, 4, 2, 1] },
  { cap: { w: 1, def: { code: "NumpadDecimal", fixed: "NumDecimal" }, label: "." }, at: [2, 4, 1, 1] },
];

export function KeysView() {
  const board = useLiveBoard();
  const layer = useApp((s) => s.layer);
  const setLayer = useApp((s) => s.setLayer);
  const [fn24, setFn24] = useState(false);
  const [linking, setLinking] = useState(false);
  const [choosing, setChoosing] = useState<string | null>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const [unit, setUnit] = useState(48);

  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => {
      // 15 units main block + 0.75 separation + 4 units numpad, ~9% gaps.
      const u = Math.min(60, Math.max(34, e.contentRect.width / 21.4));
      setUnit(Math.floor(u));
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  if (!board) return null;
  const counts = Object.fromEntries(LAYERS.map((l) => [l, Object.keys(board.keys).filter((k) => layerOf(k) === l).length]));
  const gap = Math.max(3, Math.round(unit * 0.09));
  const keyW = (w: number) => w * unit + (w - 1) * gap;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BoardHeader board={board} count={board.pads.length} bound={Object.keys(board.keys).length} onLink={() => setLinking(true)}>
        <div role="tablist" aria-label="Modifier layer" className="flex rounded-[8px] border border-line bg-bg p-0.5">
          {LAYERS.map((l) => (
            <button
              key={l}
              role="tab"
              aria-selected={layer === l}
              onClick={() => setLayer(l)}
              className={`flex h-7 items-center gap-1.5 rounded-[6px] px-3 text-[12.5px] transition-colors duration-150 ${
                layer === l ? "bg-raised text-fg shadow-[inset_0_0_0_1px_var(--color-line-strong)]" : "text-muted hover:text-fg"
              }`}
            >
              {l === "Plain" ? "No modifier" : `${l} +`}
              {counts[l] > 0 && <span className={`font-mono text-[10.5px] ${layer === l ? "text-accent" : "text-faint"}`}>{counts[l]}</span>}
            </button>
          ))}
        </div>
      </BoardHeader>

      <div className="min-h-0 flex-1 overflow-y-auto px-6">
        <div className="mb-3 flex h-8 items-center gap-3">
          {layer === "Plain" ? (
            <p className="flex items-center gap-1.5 text-warn">
              <Warning size={15} />
              Keys bound here stop reaching games and chat while Boarder runs. Numpad and F-keys are fine.
            </p>
          ) : (
            <p className="text-muted">
              Hold <span className="text-fg">{layer}</span> and press a key. Drag sounds onto keys, click a free key to pick one.
            </p>
          )}
          <div className="flex-1" />
          <button
            onClick={() => setFn24(!fn24)}
            className="h-7 rounded-ctl border border-line px-2.5 text-[12px] text-muted transition-colors hover:bg-hover hover:text-fg"
          >
            Function row: {fn24 ? "F13-F24" : "F1-F12"}
          </button>
        </div>

        <div ref={wrap} className="w-full">
          <div className="mx-auto flex w-fit items-start" style={{ gap: unit * 0.75 }}>
            <div className="flex flex-col" style={{ gap }}>
              {rowsFor(fn24).map((row, ri) => (
                <div key={ri} className="flex" style={{ gap, marginBottom: ri === 0 ? unit * 0.3 : 0 }}>
                  {row.map((cap, ci) =>
                    cap.gap ? (
                      <span key={ci} style={{ width: keyW(cap.w) }} />
                    ) : (
                      <KeyCap key={ci} cap={cap} board={board} layer={layer} width={keyW(cap.w)} height={unit} onChoose={setChoosing} />
                    ),
                  )}
                </div>
              ))}
            </div>
            <div
              className="grid"
              style={{
                gap,
                marginTop: unit * 1.3 + gap,
                gridTemplateColumns: `repeat(4, ${unit}px)`,
                gridTemplateRows: `repeat(5, ${unit}px)`,
              }}
            >
              {PAD_LAYOUT.map(({ cap, at: [c, r, w, h] }, i) => (
                <div key={i} style={{ gridColumn: `${c + 1} / span ${w}`, gridRow: `${r + 1} / span ${h}` }}>
                  <KeyCap cap={cap} board={board} layer={layer} width={keyW(w)} height={h * unit + (h - 1) * gap} onChoose={setChoosing} />
                </div>
              ))}
            </div>
          </div>
        </div>
        <div className="h-6" />
      </div>

      <LibraryDrawer board={board} />
      {linking && <GameLinkDialog boardId={board.id} onClose={() => setLinking(false)} />}
      {choosing && (
        <SoundChooser
          title={`Sound for ${choosing}`}
          onClose={() => setChoosing(null)}
          onPick={async (id) => {
            setChoosing(null);
            await attempt(api.bind(board.id, choosing, id));
          }}
        />
      )}
    </div>
  );
}

function KeyCap({
  cap,
  board,
  layer,
  width,
  height,
  onChoose,
}: {
  cap: Cap;
  board: Board;
  layer: Layer;
  width: number;
  height: number;
  onChoose: (combo: string) => void;
}) {
  const labels = useKeyLabels();
  const sounds = useSoundMap();
  const menu = useContextMenu();
  const label = cap.label ?? (cap.def ? labels(cap.def.code) : "");
  const name = cap.def ? bindableName(cap.def, label) : null;
  const combo = name ? comboFor(layer, name) : null;
  const soundId = combo ? board.keys[combo] : undefined;
  const sound = soundId ? sounds.get(soundId) : undefined;
  const progress = useApp((s) => (soundId ? s.playing[soundId] : undefined));
  const conflict = useApp((s) => (combo ? s.snap?.conflicts.includes(combo) : false));
  const queuePos = useQueuePos(soundId);
  const over = useDrag((d) => !!combo && d.over === `key:${combo}`);
  const small = height < 44;

  if (!combo) {
    const held = cap.mod && cap.mod === layer;
    return (
      <div
        aria-hidden
        className={`flex items-start rounded-[7px] border px-1.5 pt-1 font-mono transition-colors duration-200 ${
          held ? "border-accent/70 bg-[#ff7a4514] text-accent" : "border-line/60 text-faint/60"
        }`}
        style={{ width, height, fontSize: small ? 9 : 10 }}
      >
        {label}
      </div>
    );
  }

  const playing = progress !== undefined;
  const queued = queuePos > 0 && !playing;
  const shown = label || name || "";
  const display = shown.length === 1 ? shown.toUpperCase() : shown;
  return (
    <div
      role="button"
      tabIndex={0}
      data-drop={`key:${combo}`}
      title={
        sound
          ? `${combo}: ${sound.name}${conflict ? " (another app already uses this key)" : ""}${queued ? " (waiting for push-to-talk)" : ""}`
          : `${combo}: free`
      }
      onClick={() => (sound ? attempt(api.play(sound.id)) : onChoose(combo))}
      onKeyDown={(e) => e.key === "Enter" && (sound ? attempt(api.play(sound.id)) : onChoose(combo))}
      onPointerDown={(e) => sound && beginDrag(e, { soundId: sound.id, label: sound.name })}
      onContextMenu={(e) =>
        sound
          ? menu.open(e, [
              { label: "Play", icon: <Play size={14} />, onClick: () => attempt(api.play(sound.id)) },
              { label: "Change sound…", icon: <Swap size={14} />, onClick: () => onChoose(combo) },
              { label: "Edit sound…", icon: <PencilSimple size={14} />, onClick: () => useApp.getState().setEditor({ mode: "edit", soundId: sound.id }) },
              "sep",
              { label: `Free ${combo}`, icon: <X size={14} />, onClick: () => attempt(api.bind(board.id, combo, null)) },
            ])
          : menu.open(e, [{ label: "Pick a sound…", icon: <Swap size={14} />, onClick: () => onChoose(combo) }])
      }
      className={`cap group relative flex flex-col justify-between overflow-hidden px-1.5 py-1 transition-[transform,border-color,background-color] duration-100 active:translate-y-px ${
        sound ? "cap-bound" : "hover:bg-hover"
      } ${conflict ? "!border-dashed !border-warn" : ""} ${playing ? "!border-accent" : ""} ${queued ? "!border-dashed !border-accent" : ""} ${over ? "ring-2 ring-accent ring-offset-2 ring-offset-bg" : ""}`}
      style={{ width, height }}
    >
      {playing && (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 origin-left bg-accent/20 transition-transform duration-75 ease-linear"
          style={{ transform: `scaleX(${progress})` }}
        />
      )}
      <span
        className={`relative flex justify-between font-mono leading-none ${sound ? "text-muted" : "text-faint"}`}
        style={{ fontSize: small ? 9 : 10.5 }}
      >
        {display}
        {queued && <span className="text-accent tabular">{queuePos}</span>}
      </span>
      {sound ? (
        <span
          className={`relative line-clamp-2 leading-[1.15] font-medium break-words ${playing ? "text-accent" : "text-fg"}`}
          style={{ fontSize: small ? 9 : 10.5 }}
        >
          {sound.name}
        </span>
      ) : (
        <span className="relative text-center text-faint opacity-0 transition-opacity group-hover:opacity-100" style={{ fontSize: 13 }}>
          +
        </span>
      )}
      {menu.node}
    </div>
  );
}

function LibraryDrawer({ board }: { board: Board }) {
  const all = useApp((s) => s.snap?.sounds ?? NO_SOUNDS);
  const [tab, setTab] = useState<"unbound" | "all">("unbound");
  const [q, setQ] = useState("");
  const boundIds = useMemo(() => new Set(Object.values(board.keys)), [board.keys]);
  const unbound = useMemo(() => {
    const map = new Map(all.map((s) => [s.id, s]));
    return board.pads.filter((id) => !boundIds.has(id)).map((id) => map.get(id)).filter(Boolean) as Sound[];
  }, [all, board.pads, boundIds]);
  const needle = q.trim().toLowerCase();
  const list = (tab === "unbound" ? unbound : [...all].sort((a, b) => a.name.localeCompare(b.name))).filter(
    (s) => !needle || s.name.toLowerCase().includes(needle),
  );

  return (
    <section aria-label="Sounds to place" className="flex h-[168px] shrink-0 flex-col border-t border-line bg-panel">
      <div className="flex items-center gap-3 px-6 pt-3 pb-2">
        <div role="tablist" className="flex gap-1">
          {(
            [
              ["unbound", `Not on a key`, unbound.length],
              ["all", "Whole library", all.length],
            ] as const
          ).map(([id, label, n]) => (
            <button
              key={id}
              role="tab"
              aria-selected={tab === id}
              onClick={() => setTab(id)}
              className={`flex h-7 items-center gap-1.5 rounded-ctl px-2.5 text-[12.5px] transition-colors ${
                tab === id ? "bg-raised text-fg" : "text-muted hover:text-fg"
              }`}
            >
              {label}
              <span className="font-mono text-[10.5px] text-faint">{n}</span>
            </button>
          ))}
        </div>
        <div className="relative ml-auto w-60">
          <MagnifyingGlass size={14} className="absolute top-1/2 left-2.5 -translate-y-1/2 text-faint" />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Filter"
            spellCheck={false}
            className="h-7 w-full rounded-ctl border border-line bg-bg pr-2 pl-8 text-[12.5px] outline-none placeholder:text-faint focus:border-accent"
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-3">
        {list.length === 0 ? (
          <p className="pt-4 text-faint">
            {tab === "unbound"
              ? board.pads.length
                ? "Every sound on this board has a key."
                : "This board has no sounds yet. Add some from the Market, or drop files into the window."
              : "No sounds match."}
          </p>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {list.map((s) => (
              <Chip key={s.id} sound={s} />
            ))}
          </div>
        )}
      </div>
    </section>
  );
}

function Chip({ sound }: { sound: Sound }) {
  const dragging = useDrag((d) => d.item?.soundId === sound.id);
  const previewing = useApp((s) => s.playing[sound.id] !== undefined);
  return (
    <button
      onPointerDown={(e) => beginDrag(e, { soundId: sound.id, label: sound.name })}
      onClick={() => api.previewSound(sound.id)}
      title="Drag onto a key. Click to preview on your headphones."
      className={`flex h-8 items-center gap-2 rounded-ctl border px-2.5 transition-[background-color,border-color,opacity] duration-150 ${
        previewing ? "border-accent/60 bg-raised" : "border-line-strong bg-raised hover:bg-hover"
      } ${dragging ? "opacity-40" : ""}`}
    >
      <span className="max-w-48 truncate">{sound.name}</span>
      <span className="font-mono text-[10.5px] text-faint">{dur(sound.end - sound.start)}</span>
    </button>
  );
}
