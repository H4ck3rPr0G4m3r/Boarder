import { useMemo, useState } from "react";
import { Check, MagnifyingGlass, Play, X } from "@phosphor-icons/react";
import { api } from "../lib/api";
import { dur, SOURCE_LABEL } from "../lib/format";
import { NO_SOUNDS, attempt, useApp, useLiveBoard } from "../lib/store";
import { Button, IconButton, Modal, TextInput } from "./ui";

/** Adds library sounds that are not on the live board yet. */
export function LibraryPicker({ onClose }: { onClose: () => void }) {
  const sounds = useApp((s) => s.snap?.sounds ?? NO_SOUNDS);
  const board = useLiveBoard();
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const list = useMemo(() => {
    const on = new Set(board?.pads ?? []);
    const needle = q.trim().toLowerCase();
    return sounds
      .filter((s) => !on.has(s.id))
      .filter((s) => !needle || s.name.toLowerCase().includes(needle))
      .sort((a, b) => b.added - a.added);
  }, [sounds, board, q]);
  if (!board) return null;
  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));

  return (
    <Modal label="Add from library" onClose={onClose} className="flex h-[min(620px,82vh)] w-[560px] flex-col">
      <div className="flex items-center gap-3 border-b border-line p-4">
        <div className="relative flex-1">
          <MagnifyingGlass size={15} className="absolute top-1/2 left-2.5 -translate-y-1/2 text-faint" />
          <TextInput autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search your library" className="w-full pl-8" />
        </div>
        <IconButton label="Close" onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {list.length === 0 && (
          <div className="grid h-full place-items-center px-8 text-center text-muted">
            {sounds.length === 0 ? "Your library is empty. Import a file or grab sounds from the Market." : "Every matching sound is already on this board."}
          </div>
        )}
        {list.map((s) => {
          const on = picked.includes(s.id);
          return (
            <div
              key={s.id}
              role="checkbox"
              aria-checked={on}
              tabIndex={0}
              onClick={() => toggle(s.id)}
              onKeyDown={(e) => e.key === " " && (e.preventDefault(), toggle(s.id))}
              className={`flex items-center gap-3 rounded-ctl px-2 py-1.5 transition-colors ${on ? "bg-raised" : "hover:bg-hover"}`}
            >
              <span
                className={`grid size-[18px] shrink-0 place-items-center rounded-[5px] border ${
                  on ? "border-accent bg-accent text-accent-ink" : "border-line-strong"
                }`}
              >
                {on && <Check size={12} weight="bold" />}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate">{s.name}</span>
                <span className="block text-[11px] text-faint">{SOURCE_LABEL[s.source.kind] ?? "Imported"}</span>
              </span>
              <span className="font-mono text-[11px] text-faint">{dur(s.end - s.start)}</span>
              <IconButton
                label={`Preview ${s.name}`}
                className="size-7"
                onClick={(e) => {
                  e.stopPropagation();
                  api.previewSound(s.id);
                }}
              >
                <Play size={13} weight="fill" />
              </IconButton>
            </div>
          );
        })}
      </div>
      <div className="flex items-center justify-between border-t border-line p-4">
        <span className="text-muted">{picked.length ? `${picked.length} selected` : "Pick sounds to add"}</span>
        <Button
          variant="primary"
          disabled={!picked.length}
          onClick={async () => {
            await attempt(api.boardAddPads(board.id, picked));
            onClose();
          }}
        >
          Add to {board.name}
        </Button>
      </div>
    </Modal>
  );
}
