import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "./lib/api";
import { setDropHandler } from "./lib/drag";
import { attempt, useApp } from "./lib/store";
import { TitleBar } from "./components/TitleBar";
import { Rail } from "./components/Rail";
import { BottomBar } from "./components/BottomBar";
import { PadsView, AUDIO_EXTENSIONS } from "./components/PadsView";
import { KeysView } from "./components/KeysView";
import { MarketView } from "./components/MarketView";
import { SettingsView } from "./components/SettingsView";
import { TrimEditor } from "./components/TrimEditor";
import { Setup } from "./components/Setup";
import { DragGhost, DropOverlay, Toasts } from "./components/Overlays";

type Levels = { mic: number; call: number; monitor: number; playing: { id: string; p: number }[] };

function keyTargetAt(x: number, y: number): string | null {
  const t = document.elementFromPoint(x, y)?.closest("[data-drop]")?.getAttribute("data-drop");
  return t?.startsWith("key:") ? t.slice(4) : null;
}

export function App() {
  const snap = useApp((s) => s.snap);
  const view = useApp((s) => s.view);
  const [fileDrag, setFileDrag] = useState<{ active: boolean; target: string | null }>({ active: false, target: null });

  useEffect(() => {
    const { refresh, toast } = useApp.getState();
    refresh();
    const subs = [
      listen("changed", () => refresh()),
      listen("status", () => refresh()),
      listen<{ kind: "board" | "mic" | "info"; text: string }>("toast", (e) => toast(e.payload.kind, e.payload.text)),
      listen<Levels>("levels", (e) => {
        const playing: Record<string, number> = {};
        for (const p of e.payload.playing) playing[p.id] = p.p;
        useApp.setState({ levels: { mic: e.payload.mic, call: e.payload.call, monitor: e.payload.monitor }, playing });
      }),
      getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        const dpr = window.devicePixelRatio || 1;
        if (p.type === "enter" || p.type === "over") {
          setFileDrag({ active: true, target: keyTargetAt(p.position.x / dpr, p.position.y / dpr) });
        } else if (p.type === "leave") {
          setFileDrag({ active: false, target: null });
        } else if (p.type === "drop") {
          const target = keyTargetAt(p.position.x / dpr, p.position.y / dpr);
          setFileDrag({ active: false, target: null });
          const files = p.paths.filter((f) => AUDIO_EXTENSIONS.includes(f.split(".").pop()?.toLowerCase() ?? ""));
          if (files.length < p.paths.length) toast("info", "Some files were skipped: only audio and video files can be imported.");
          if (files.length) useApp.getState().importFiles(files, target);
        }
      }),
    ];

    // Sounds dragged onto keys or pads.
    setDropHandler((target, item) => {
      const s = useApp.getState().snap;
      const board = s?.boards.find((b) => b.id === s.live);
      if (!board) return;
      if (target.startsWith("key:")) {
        attempt(api.bind(board.id, target.slice(4), item.soundId));
      } else if (target.startsWith("pad:")) {
        const to = Number(target.slice(4));
        const pads = board.pads.filter((p) => p !== item.soundId);
        const from = board.pads.indexOf(item.soundId);
        pads.splice(from >= 0 && from < to ? to - 1 : to, 0, item.soundId);
        attempt(api.boardSetPads(board.id, pads));
      }
    });

    return () => {
      subs.forEach((p) => p.then((un) => un()));
    };
  }, []);

  if (!snap) return <div className="h-full bg-bg" />;

  return (
    <div className="flex h-full flex-col">
      <TitleBar />
      <div className="flex min-h-0 flex-1">
        <Rail />
        <main className="flex min-w-0 flex-1 flex-col">
          {view === "pads" && <PadsView />}
          {view === "keys" && <KeysView />}
          {view === "market" && <MarketView />}
          {view === "settings" && <SettingsView />}
        </main>
      </div>
      <BottomBar />
      <TrimEditor />
      <Setup />
      <Toasts />
      <DragGhost />
      <DropOverlay {...fileDrag} />
    </div>
  );
}
