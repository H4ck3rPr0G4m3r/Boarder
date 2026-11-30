import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Books,
  FileArrowDown,
  GameController,
  Keyboard,
  PencilSimple,
  Play,
  Plus,
  Storefront,
  Trash,
  X,
} from "@phosphor-icons/react";
import { api, type Board, type Sound } from "../lib/api";
import { beginDrag, useDrag } from "../lib/drag";
import { dur } from "../lib/format";
import { attempt, useApp, useLiveBoard, useQueuePos, useSoundMap } from "../lib/store";
import { BindDialog } from "./BindDialog";
import { GameLinkDialog } from "./GameLinkDialog";
import { LibraryPicker } from "./LibraryPicker";
import { Button, Kbd, useContextMenu } from "./ui";

export const AUDIO_EXTENSIONS = ["mp3", "wav", "ogg", "flac", "m4a", "mp4", "mov", "aac"];

export async function pickFiles() {
  const picked = await openDialog({
    multiple: true,
    title: "Import sounds",
    filters: [{ name: "Audio and video", extensions: AUDIO_EXTENSIONS }],
  });
  const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
  if (paths.length) useApp.getState().importFiles(paths);
}

export function PadsView() {
  const board = useLiveBoard();
  const sounds = useSoundMap();
  const [binding, setBinding] = useState<string | null>(null);
  const [picker, setPicker] = useState(false);
  const [linking, setLinking] = useState(false);
  const menu = useContextMenu();
  if (!board) return null;

  const keyOf = new Map(Object.entries(board.keys).map(([k, v]) => [v, k]));
  const pads = board.pads.map((id) => sounds.get(id)).filter(Boolean) as Sound[];
  const bound = Object.keys(board.keys).length;

  const padMenu = (e: React.MouseEvent, s: Sound) =>
    menu.open(e, [
      { label: "Play", icon: <Play size={14} />, onClick: () => attempt(api.play(s.id)) },
      { label: "Edit sound…", icon: <PencilSimple size={14} />, onClick: () => useApp.getState().setEditor({ mode: "edit", soundId: s.id }) },
      { label: keyOf.has(s.id) ? "Change key…" : "Assign key…", icon: <Keyboard size={14} />, onClick: () => setBinding(s.id) },
      ...(keyOf.has(s.id)
        ? [{ label: "Remove key", icon: <X size={14} />, onClick: () => attempt(api.bind(board.id, keyOf.get(s.id)!, null)) }]
        : []),
      "sep",
      { label: "Remove from board", icon: <X size={14} />, onClick: () => attempt(api.boardRemovePad(board.id, s.id)) },
      { label: "Delete from library", icon: <Trash size={14} />, danger: true, onClick: () => attempt(api.soundDelete(s.id)) },
    ]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BoardHeader board={board} count={pads.length} bound={bound} onLink={() => setLinking(true)}>
        <Button onClick={() => setPicker(true)}>
          <Books size={15} />
          From library
        </Button>
        <Button onClick={pickFiles}>
          <FileArrowDown size={15} />
          Import
        </Button>
        <Button variant="primary" onClick={() => useApp.getState().setView("market")}>
          <Storefront size={15} />
          Market
        </Button>
      </BoardHeader>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 pt-1 pb-6">
        {pads.length === 0 ? (
          <EmptyBoard name={board.name} onLibrary={() => setPicker(true)} />
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(164px,1fr))] gap-2.5">
            {pads.map((s, i) => (
              <Pad key={s.id} sound={s} index={i} combo={keyOf.get(s.id)} onMenu={(e) => padMenu(e, s)} />
            ))}
            <button
              onClick={() => setPicker(true)}
              data-drop={`pad:${pads.length}`}
              className="flex h-[88px] items-center justify-center gap-1.5 rounded-card border border-dashed border-line-strong text-faint transition-colors hover:border-faint hover:text-muted"
            >
              <Plus size={15} />
              Add sounds
            </button>
          </div>
        )}
      </div>
      {menu.node}
      {binding && <BindDialog soundId={binding} onClose={() => setBinding(null)} />}
      {picker && <LibraryPicker onClose={() => setPicker(false)} />}
      {linking && <GameLinkDialog boardId={board.id} onClose={() => setLinking(false)} />}
    </div>
  );
}

export function BoardHeader({
  board,
  count,
  bound,
  onLink,
  children,
}: {
  board: Board;
  count: number;
  bound: number;
  onLink: () => void;
  children?: React.ReactNode;
}) {
  const games = board.games.map((g) => g.replace(/\.exe$/, ""));
  return (
    <div className="flex items-end justify-between gap-4 px-6 pt-6 pb-4">
      <div className="min-w-0">
        <h1 className="truncate text-[22px] leading-tight font-semibold tracking-[-0.02em]">{board.name}</h1>
        <div className="mt-1.5 flex items-center gap-3 text-muted">
          <span className="tabular">
            {count} {count === 1 ? "sound" : "sounds"}, {bound} on keys
          </span>
          <span className="h-3 w-px bg-line-strong" />
          <button onClick={onLink} className="flex items-center gap-1.5 transition-colors hover:text-fg">
            <GameController size={14} />
            {games.length ? (
              <span className="max-w-72 truncate">Auto-live in {games.join(", ")}</span>
            ) : (
              <span>Link to a game</span>
            )}
          </button>
        </div>
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}

function Pad({ sound, index, combo, onMenu }: { sound: Sound; index: number; combo?: string; onMenu: (e: React.MouseEvent) => void }) {
  const progress = useApp((s) => s.playing[sound.id]);
  const conflict = useApp((s) => (combo ? s.snap?.conflicts.includes(combo) : false));
  const over = useDrag((d) => d.over === `pad:${index}` && d.item?.soundId !== sound.id);
  const dragging = useDrag((d) => d.item?.soundId === sound.id && d.item.fromPad);
  const queuePos = useQueuePos(sound.id);
  const playing = progress !== undefined;
  const queued = queuePos > 0 && !playing;
  return (
    <div
      role="button"
      tabIndex={0}
      data-drop={`pad:${index}`}
      aria-label={queued ? `${sound.name}, waiting for push-to-talk` : `Play ${sound.name}`}
      onClick={() => attempt(api.play(sound.id))}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), attempt(api.play(sound.id)))}
      onContextMenu={onMenu}
      onPointerDown={(e) => beginDrag(e, { soundId: sound.id, label: sound.name, fromPad: true })}
      className={`group relative flex h-[88px] flex-col justify-between overflow-hidden rounded-card border p-3 text-left transition-[border-color,background-color,transform,opacity] duration-150 active:scale-[0.98] ${
        playing
          ? "border-accent/70 bg-raised"
          : queued
            ? "border-dashed border-accent/70 bg-raised hover:bg-hover"
            : "border-line bg-raised hover:border-line-strong hover:bg-hover"
      } ${over ? "ring-2 ring-accent ring-offset-2 ring-offset-bg" : ""} ${dragging ? "opacity-40" : ""}`}
    >
      <span
        aria-hidden
        className="pointer-events-none absolute inset-0 origin-left bg-accent/14 transition-transform duration-75 ease-linear"
        style={{ transform: `scaleX(${playing ? progress : 0})` }}
      />
      <span className={`relative line-clamp-2 leading-snug font-medium break-words ${playing ? "text-accent" : "text-fg"}`}>
        {sound.name}
      </span>
      <span className="relative flex items-center justify-between">
        {combo ? (
          <span title={conflict ? "Another app already uses this key" : undefined} className={conflict ? "text-warn" : ""}>
            <Kbd combo={combo} small dim={conflict} />
          </span>
        ) : (
          <span className="text-[11px] text-faint opacity-0 transition-opacity group-hover:opacity-100">No key</span>
        )}
        {queued ? (
          <span className="font-mono text-[11px] text-accent tabular" title="Plays on your next push-to-talk press">
            {queuePos === 1 ? "next" : `#${queuePos}`}
          </span>
        ) : (
          <span className="font-mono text-[11px] text-faint tabular">{dur(sound.end - sound.start)}</span>
        )}
      </span>
    </div>
  );
}

function EmptyBoard({ name, onLibrary }: { name: string; onLibrary: () => void }) {
  const hasLibrary = useApp((s) => (s.snap?.sounds.length ?? 0) > 0);
  return (
    <div className="grid h-full min-h-80 place-items-center rounded-card border border-dashed border-line-strong">
      <div className="flex max-w-md flex-col items-center px-6 text-center">
        <div className="grid grid-cols-2 gap-1.5" aria-hidden>
          {[0, 1, 2, 3].map((i) => (
            <span key={i} className={`size-7 rounded-[7px] ${i === 3 ? "bg-accent" : "bg-line-strong"}`} />
          ))}
        </div>
        <h2 className="mt-5 text-[16px] font-semibold">{name} has no sounds yet</h2>
        <p className="mt-1.5 text-muted">
          Drop audio or video files anywhere in this window, grab something from the Market
          {hasLibrary ? ", or reuse sounds from your library." : "."}
        </p>
        <div className="mt-5 flex gap-2">
          <Button variant="primary" onClick={() => useApp.getState().setView("market")}>
            <Storefront size={15} />
            Open Market
          </Button>
          <Button onClick={pickFiles}>
            <FileArrowDown size={15} />
            Import files
          </Button>
          {hasLibrary && (
            <Button onClick={onLibrary}>
              <Books size={15} />
              From library
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
