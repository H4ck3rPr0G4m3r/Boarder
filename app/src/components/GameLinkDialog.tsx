import { useEffect, useMemo, useState } from "react";
import { ArrowsClockwise, Check, GameController, X } from "@phosphor-icons/react";
import { api, type RunningApp } from "../lib/api";
import { NO_BOARDS, attempt, useApp } from "../lib/store";
import { Button, IconButton, Modal, TextInput } from "./ui";

/** Picks the games (executables) that make a board live when they are in the foreground. */
export function GameLinkDialog({ boardId, onClose }: { boardId: string; onClose: () => void }) {
  // Select the stored array and derive from it: a selector that returns a new array on
  // every read (e.g. .filter) makes zustand re-render forever and blanks the window.
  const boards = useApp((s) => s.snap?.boards ?? NO_BOARDS);
  const board = boards.find((b) => b.id === boardId);
  const others = useMemo(() => boards.filter((b) => b.id !== boardId), [boards, boardId]);
  const [apps, setApps] = useState<RunningApp[] | null>(null);
  const [games, setGames] = useState<string[]>(board?.games ?? []);
  const [manual, setManual] = useState("");

  const load = () => {
    setApps(null);
    api.runningApps().then(setApps, () => setApps([]));
  };
  useEffect(load, []);
  if (!board) return null;

  const toggle = (exe: string) => setGames((g) => (g.includes(exe) ? g.filter((x) => x !== exe) : [...g, exe]));
  const owner = (exe: string) => others.find((b) => b.games.includes(exe))?.name;
  const addManual = () => {
    let exe = manual.trim().toLowerCase();
    if (!exe) return;
    if (!exe.endsWith(".exe")) exe += ".exe";
    if (!games.includes(exe)) setGames([...games, exe]);
    setManual("");
  };
  const notRunning = games.filter((g) => !apps?.some((a) => a.exe === g));

  return (
    <Modal onClose={onClose} label="Link games" className="flex max-h-[80vh] w-[520px] flex-col">
      <div className="flex items-start gap-3 border-b border-line p-5">
        <span className="mt-0.5 grid size-9 place-items-center rounded-card bg-raised text-accent">
          <GameController size={18} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="text-[15px] font-semibold">Link {board.name} to games</h2>
          <p className="mt-1 text-muted">When one of these is in the foreground, {board.name} becomes the live board.</p>
        </div>
        <IconButton label="Close" onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        <div className="flex items-center justify-between px-2 pb-2">
          <span className="text-[11px] font-medium text-faint">Running now</span>
          <IconButton label="Refresh" onClick={load} className="size-7">
            <ArrowsClockwise size={14} />
          </IconButton>
        </div>
        {apps === null && <div className="px-2 py-6 text-center text-faint">Looking for open apps…</div>}
        {apps?.length === 0 && <div className="px-2 py-6 text-center text-faint">No windows found. Start the game, then refresh.</div>}
        {[...notRunning.map((exe) => ({ exe, title: "Not running" })), ...(apps ?? [])].map((a) => {
          const on = games.includes(a.exe);
          const taken = owner(a.exe);
          return (
            <button
              key={a.exe}
              onClick={() => toggle(a.exe)}
              className={`flex w-full items-center gap-3 rounded-ctl px-2 py-2 text-left transition-colors ${on ? "bg-raised" : "hover:bg-hover"}`}
            >
              <span
                className={`grid size-[18px] shrink-0 place-items-center rounded-[5px] border ${
                  on ? "border-accent bg-accent text-accent-ink" : "border-line-strong"
                }`}
              >
                {on && <Check size={12} weight="bold" />}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate">{a.title}</span>
                <span className="block truncate font-mono text-[11px] text-faint">{a.exe}</span>
              </span>
              {taken && <span className="text-[11px] text-warn">Linked to {taken}</span>}
            </button>
          );
        })}
      </div>

      <div className="flex items-center gap-2 border-t border-line p-4">
        <TextInput
          value={manual}
          onChange={(e) => setManual(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && addManual()}
          placeholder="Or type an exe name, e.g. cs2.exe"
          className="flex-1"
        />
        <Button onClick={addManual} disabled={!manual.trim()}>
          Add
        </Button>
        <span className="w-2" />
        <Button
          variant="primary"
          onClick={async () => {
            await attempt(api.boardSetGames(boardId, games));
            onClose();
          }}
        >
          Save
        </Button>
      </div>
    </Modal>
  );
}
