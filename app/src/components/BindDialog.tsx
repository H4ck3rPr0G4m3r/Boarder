import { useEffect, useState } from "react";
import { Keyboard, Warning } from "@phosphor-icons/react";
import { api } from "../lib/api";
import { captureHotkey, canonical } from "../lib/keys";
import { attempt, useApp, useLiveBoard, useSoundMap } from "../lib/store";
import { Button, Kbd, Modal } from "./ui";

/** "Press the key for <sound>" on the live board. */
export function BindDialog({ soundId, onClose }: { soundId: string; onClose: () => void }) {
  const board = useLiveBoard();
  const sounds = useSoundMap();
  const globals = useApp((s) => s.snap?.settings.keys);
  const [combo, setCombo] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const sound = sounds.get(soundId);
  const current = board && Object.entries(board.keys).find(([, v]) => v === soundId)?.[0];

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Enter") return;
      e.preventDefault();
      const c = captureHotkey(e, { allowPlain: true });
      if ("pending" in c) return;
      if ("error" in c) {
        setError(c.error);
        return;
      }
      setError(null);
      setCombo(canonical(c.combo));
    };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, []);

  if (!board || !sound) return null;
  const takenBy = combo ? board.keys[combo] : undefined;
  const takenName = takenBy && takenBy !== soundId ? sounds.get(takenBy)?.name : undefined;
  const isGlobal = combo && globals && Object.values(globals).some((g) => g && canonical(g) === combo);
  const plain = combo && !combo.includes("+") && /^[A-Z0-9]$/.test(combo);

  const save = async () => {
    if (!combo) return;
    const ok = await attempt(api.bind(board.id, combo, soundId));
    if (ok !== undefined) onClose();
  };

  return (
    <Modal label="Assign key" onClose={onClose} className="w-[420px] p-6">
      <div className="flex items-center gap-2 text-muted">
        <Keyboard size={16} />
        <span>Assign a key on {board.name}</span>
      </div>
      <h2 className="mt-1 truncate text-[17px] font-semibold">{sound.name}</h2>

      <div
        className={`mt-5 grid h-24 place-items-center rounded-card border border-dashed transition-colors ${
          combo ? "border-line-strong bg-raised" : "border-accent/60 bg-[#ff7a450d]"
        }`}
      >
        {combo ? <span className="scale-125"><Kbd combo={combo} /></span> : <span className="text-muted">Press a key or combination…</span>}
      </div>

      <div className="mt-3 min-h-10 text-[12.5px]">
        {error && <p className="text-warn">{error}</p>}
        {isGlobal && <p className="text-warn">That's a global key in Settings. Pick another.</p>}
        {!isGlobal && takenName && (
          <p className="text-muted">
            Currently <span className="text-fg">{takenName}</span>. Saving moves the key to this sound.
          </p>
        )}
        {!isGlobal && plain && (
          <p className="flex items-start gap-1.5 text-warn">
            <Warning size={14} className="mt-0.5 shrink-0" />
            {combo} on its own stops reaching games and chat while Boarder runs. Alt, Ctrl or the numpad are safer.
          </p>
        )}
        {!combo && current && (
          <p className="text-muted">
            Now on <Kbd combo={current} small />
          </p>
        )}
      </div>

      <div className="mt-4 flex justify-end gap-2">
        {current && (
          <Button
            variant="danger"
            className="mr-auto"
            onClick={async () => {
              await attempt(api.bind(board.id, current, null));
              onClose();
            }}
          >
            Remove key
          </Button>
        )}
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" disabled={!combo || !!isGlobal} onClick={save}>
          Assign
        </Button>
      </div>
    </Modal>
  );
}
