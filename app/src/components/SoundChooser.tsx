import { useMemo, useState } from "react";
import { MagnifyingGlass, Play, X } from "@phosphor-icons/react";
import { api } from "../lib/api";
import { dur } from "../lib/format";
import { NO_SOUNDS, useApp, useLiveBoard } from "../lib/store";
import { IconButton, Kbd, Modal, TextInput } from "./ui";

/** Pick one sound (for a key). This board's sounds first, then the rest of the library. */
export function SoundChooser({ title, onPick, onClose }: { title: string; onPick: (id: string) => void; onClose: () => void }) {
  const sounds = useApp((s) => s.snap?.sounds ?? NO_SOUNDS);
  const board = useLiveBoard();
  const [q, setQ] = useState("");
  const keyOf = useMemo(() => new Map(Object.entries(board?.keys ?? {}).map(([k, v]) => [v, k])), [board]);
  const list = useMemo(() => {
    const on = new Set(board?.pads ?? []);
    const needle = q.trim().toLowerCase();
    return sounds
      .filter((s) => !needle || s.name.toLowerCase().includes(needle))
      .sort((a, b) => Number(on.has(b.id)) - Number(on.has(a.id)) || a.name.localeCompare(b.name));
  }, [sounds, board, q]);

  return (
    <Modal label={title} onClose={onClose} className="flex h-[min(560px,80vh)] w-[480px] flex-col">
      <div className="flex items-center gap-3 border-b border-line p-4">
        <div className="min-w-0 flex-1">
          <h2 className="mb-2 truncate text-[14px] font-semibold">{title}</h2>
          <div className="relative">
            <MagnifyingGlass size={15} className="absolute top-1/2 left-2.5 -translate-y-1/2 text-faint" />
            <TextInput
              autoFocus
              value={q}
              onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && list[0] && onPick(list[0].id)}
              placeholder="Search sounds"
              className="w-full pl-8"
            />
          </div>
        </div>
        <IconButton label="Close" onClick={onClose} className="self-start">
          <X size={15} />
        </IconButton>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {list.length === 0 && <p className="p-6 text-center text-muted">No sounds yet. Add some from the Market first.</p>}
        {list.map((s) => (
          <div key={s.id} className="group flex items-center gap-2 rounded-ctl pr-1 hover:bg-hover">
            <button onClick={() => onPick(s.id)} className="flex min-w-0 flex-1 items-center gap-3 px-2 py-2 text-left">
              <span className="min-w-0 flex-1 truncate">{s.name}</span>
              {keyOf.get(s.id) && <Kbd combo={keyOf.get(s.id)!} small dim />}
              <span className="font-mono text-[11px] text-faint">{dur(s.end - s.start)}</span>
            </button>
            <IconButton label={`Preview ${s.name}`} className="size-7" onClick={() => api.previewSound(s.id)}>
              <Play size={13} weight="fill" />
            </IconButton>
          </div>
        ))}
      </div>
    </Modal>
  );
}
