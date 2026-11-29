import { useEffect, useRef, useState } from "react";
import { GameController, GearSix, PencilSimple, Plus, Storefront, Trash } from "@phosphor-icons/react";
import { api } from "../lib/api";
import { attempt, useApp } from "../lib/store";
import { useContextMenu } from "./ui";
import { GameLinkDialog } from "./GameLinkDialog";

export function Rail() {
  const snap = useApp((s) => s.snap);
  const view = useApp((s) => s.view);
  const setView = useApp((s) => s.setView);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [linking, setLinking] = useState<string | null>(null);
  const menu = useContextMenu();
  if (!snap) return null;
  const onBoard = view === "pads" || view === "keys";

  const open = (id: string) => {
    if (id !== snap.live) attempt(api.boardActivate(id));
    if (!onBoard) setView("pads");
  };

  return (
    <nav className="flex w-[212px] shrink-0 flex-col border-r border-line bg-panel" aria-label="Boards">
      <div className="flex items-center justify-between px-4 pt-4 pb-2">
        <span className="text-[11px] font-medium text-faint">Boards</span>
        <button
          aria-label="New board"
          title="New board"
          onClick={() => setCreating(true)}
          className="grid size-6 place-items-center rounded-ctl text-faint transition-colors hover:bg-hover hover:text-fg"
        >
          <Plus size={13} weight="bold" />
        </button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2">
        {snap.boards.map((b) => {
          const live = b.id === snap.live;
          const sel = live && onBoard;
          if (renaming === b.id)
            return (
              <NameInput
                key={b.id}
                initial={b.name}
                onDone={(name) => {
                  setRenaming(null);
                  if (name && name !== b.name) attempt(api.boardRename(b.id, name));
                }}
              />
            );
          return (
            <button
              key={b.id}
              onClick={() => open(b.id)}
              onDoubleClick={() => setRenaming(b.id)}
              onContextMenu={(e) =>
                menu.open(e, [
                  { label: "Rename", icon: <PencilSimple size={14} />, onClick: () => setRenaming(b.id) },
                  { label: "Link to games…", icon: <GameController size={14} />, onClick: () => setLinking(b.id) },
                  "sep",
                  {
                    label: "Delete board",
                    icon: <Trash size={14} />,
                    danger: true,
                    disabled: snap.boards.length <= 1,
                    onClick: () => attempt(api.boardDelete(b.id)),
                  },
                ])
              }
              className={`group relative flex h-9 shrink-0 items-center gap-2 rounded-ctl pr-2 pl-3 text-left transition-colors duration-150 ${
                sel ? "bg-raised text-fg" : live ? "text-fg hover:bg-hover" : "text-muted hover:bg-hover hover:text-fg"
              }`}
            >
              {live && <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent" aria-hidden />}
              <span className="min-w-0 flex-1 truncate">{b.name}</span>
              {b.games.length > 0 && (
                <span title={`Auto-switches for ${b.games.join(", ")}`} className="flex items-center text-faint">
                  <GameController size={14} />
                </span>
              )}
              {live && <span className="text-[10.5px] font-medium text-accent">Live</span>}
            </button>
          );
        })}
        {creating && (
          <NameInput
            initial=""
            placeholder="Board name"
            onDone={async (name) => {
              setCreating(false);
              if (!name) return;
              const id = await attempt(api.boardCreate(name));
              if (id) {
                await attempt(api.boardActivate(id));
                setView("pads");
              }
            }}
          />
        )}
      </div>

      <div className="flex flex-col gap-0.5 border-t border-line p-2">
        <NavItem icon={<Storefront size={16} />} label="Market" active={view === "market"} onClick={() => setView("market")} />
        <NavItem icon={<GearSix size={16} />} label="Settings" active={view === "settings"} onClick={() => setView("settings")} />
      </div>
      {menu.node}
      {linking && <GameLinkDialog boardId={linking} onClose={() => setLinking(null)} />}
    </nav>
  );
}

function NavItem({ icon, label, active, onClick }: { icon: React.ReactNode; label: string; active: boolean; onClick: () => void }) {
  return (
    <button
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={`flex h-9 items-center gap-2.5 rounded-ctl px-3 transition-colors duration-150 ${
        active ? "bg-raised text-fg" : "text-muted hover:bg-hover hover:text-fg"
      }`}
    >
      <span className={active ? "text-accent" : ""}>{icon}</span>
      {label}
    </button>
  );
}

function NameInput({ initial, placeholder, onDone }: { initial: string; placeholder?: string; onDone: (v: string) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  const finish = (v: string) => {
    if (done.current) return;
    done.current = true;
    onDone(v.trim());
  };
  return (
    <input
      ref={ref}
      defaultValue={initial}
      placeholder={placeholder}
      maxLength={48}
      spellCheck={false}
      onBlur={(e) => finish(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === "Enter") finish(e.currentTarget.value);
        if (e.key === "Escape") finish(initial);
      }}
      className="h-9 shrink-0 rounded-ctl border border-accent bg-bg px-3 text-[13px] text-fg outline-none placeholder:text-faint"
    />
  );
}
