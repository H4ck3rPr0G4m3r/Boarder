import { CheckCircle, GameController, HourglassSimple, Info, MicrophoneSlash, WarningCircle, FileArrowDown } from "@phosphor-icons/react";
import { useDrag } from "../lib/drag";
import { useApp } from "../lib/store";

export function Toasts() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismiss);
  return (
    <div className="pointer-events-none fixed right-4 bottom-16 z-50 flex w-80 flex-col items-end gap-2" aria-live="polite">
      {toasts.map((t) => (
        <button
          key={t.id}
          onClick={() => dismiss(t.id)}
          className={`anim-toast pointer-events-auto flex max-w-full items-start gap-2.5 rounded-card border bg-raised px-3.5 py-2.5 text-left shadow-xl shadow-black/40 ${
            t.kind === "error" ? "border-bad/40" : "border-line-strong"
          }`}
        >
          <span className="mt-px shrink-0">
            {t.kind === "error" ? (
              <WarningCircle size={16} weight="fill" className="text-bad" />
            ) : t.kind === "board" ? (
              <GameController size={16} className="text-accent" />
            ) : t.kind === "mic" ? (
              <MicrophoneSlash size={16} className="text-muted" />
            ) : t.kind === "queue" ? (
              <HourglassSimple size={16} className="text-accent" />
            ) : t.kind === "ok" ? (
              <CheckCircle size={16} weight="fill" className="text-accent" />
            ) : (
              <Info size={16} className="text-muted" />
            )}
          </span>
          <span className="min-w-0 break-words">{t.text}</span>
        </button>
      ))}
    </div>
  );
}

/** The sound being dragged, following the pointer. */
export function DragGhost() {
  const { item, x, y, over } = useDrag();
  if (!item) return null;
  const target = over?.startsWith("key:") ? over.slice(4) : null;
  return (
    <div
      className="pointer-events-none fixed z-50 flex -translate-x-1/2 -translate-y-[130%] items-center gap-2 rounded-ctl border border-accent bg-raised px-3 py-1.5 shadow-xl shadow-black/50"
      style={{ left: x, top: y }}
    >
      <span className="max-w-56 truncate font-medium">{item.label}</span>
      {target && <span className="font-mono text-[11px] text-accent">{target}</span>}
    </div>
  );
}

/** Shown while files are dragged over the window from Explorer. Light, so keys and pads
 * stay visible: dropping onto a key binds the new sound to it. */
export function DropOverlay({ active, target }: { active: boolean; target: string | null }) {
  if (!active) return null;
  return (
    <div className="anim-fade pointer-events-none fixed inset-0 z-40 rounded-[2px] border-2 border-accent/80 bg-[#ff7a4508]">
      <div className="absolute top-14 left-1/2 flex -translate-x-1/2 items-center gap-2.5 rounded-card border border-accent/60 bg-raised px-4 py-2.5 shadow-xl shadow-black/50">
        <FileArrowDown size={18} className="text-accent" />
        <span className="font-medium">{target ? `Drop to import onto ${target}` : "Drop to import"}</span>
        <span className="text-muted">audio or video</span>
      </div>
    </div>
  );
}
