import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, X, SquaresFour, Keyboard } from "@phosphor-icons/react";
import { useApp, type View } from "../lib/store";

function Mark() {
  // The app mark: four pads, one lit.
  return (
    <span className="grid size-[14px] grid-cols-2 gap-[2px]" aria-hidden>
      <span className="rounded-[2px] bg-muted/70" />
      <span className="rounded-[2px] bg-muted/70" />
      <span className="rounded-[2px] bg-muted/70" />
      <span className="rounded-[2px] bg-accent" />
    </span>
  );
}

const BOARD_VIEWS: { v: View; label: string; icon: React.ReactNode }[] = [
  { v: "pads", label: "Pads", icon: <SquaresFour size={15} /> },
  { v: "keys", label: "Keys", icon: <Keyboard size={15} /> },
];

export function TitleBar() {
  const view = useApp((s) => s.view);
  const setView = useApp((s) => s.setView);
  const win = getCurrentWindow();
  const onBoard = view === "pads" || view === "keys";
  return (
    <header
      data-tauri-drag-region
      className="relative flex h-11 shrink-0 items-center border-b border-line bg-panel pl-4"
      onDoubleClick={(e) => e.target === e.currentTarget && win.toggleMaximize()}
    >
      <span data-tauri-drag-region className="pointer-events-none flex items-center gap-2.5">
        <Mark />
        <span className="text-[13px] font-semibold tracking-[-0.01em]">Boarder</span>
      </span>

      {onBoard && (
        <div
          role="tablist"
          aria-label="Board view"
          className="absolute left-1/2 flex -translate-x-1/2 rounded-[8px] border border-line bg-bg p-0.5"
        >
          {BOARD_VIEWS.map(({ v, label, icon }) => (
            <button
              key={v}
              role="tab"
              aria-selected={view === v}
              onClick={() => setView(v)}
              className={`flex h-7 items-center gap-1.5 rounded-[6px] px-3 text-[12.5px] transition-colors duration-150 ${
                view === v ? "bg-raised text-fg shadow-[inset_0_0_0_1px_var(--color-line-strong)]" : "text-muted hover:text-fg"
              }`}
            >
              {icon}
              {label}
            </button>
          ))}
        </div>
      )}

      <div data-tauri-drag-region className="flex-1 self-stretch" />
      <button
        aria-label="Minimize"
        onClick={() => win.minimize()}
        className="grid h-11 w-12 place-items-center text-muted transition-colors hover:bg-hover hover:text-fg"
      >
        <Minus size={15} />
      </button>
      <button
        aria-label="Close to tray"
        title="Close to tray (sounds and hotkeys keep working)"
        onClick={() => win.close()}
        className="grid h-11 w-12 place-items-center text-muted transition-colors hover:bg-bad hover:text-white"
      >
        <X size={15} />
      </button>
    </header>
  );
}
