import { useEffect, useState } from "react";
import { ArrowRight, Headphones, Microphone, MicrophoneSlash, Stop, Warning } from "@phosphor-icons/react";
import { api } from "../lib/api";
import { attempt, useApp } from "../lib/store";
import { pct } from "../lib/format";
import { Kbd, Meter, Slider } from "./ui";

/** Always visible: where audio goes, how loud, and the panic button. */
export function BottomBar() {
  const snap = useApp((s) => s.snap);
  const levels = useApp((s) => s.levels);
  const setView = useApp((s) => s.setView);
  const [monitor, setMonitor] = useState(snap?.settings.monitor_volume ?? 0.6);
  useEffect(() => {
    if (snap) setMonitor(snap.settings.monitor_volume);
  }, [snap?.settings.monitor_volume]);
  if (!snap) return null;
  const { status, settings, micMuted } = snap;
  const callBroken = status.call.state === "error";
  const notSetUp = !settings.routing.call;
  const micBroken = status.mic.state === "error";
  const stopKey = settings.keys.stop_all;

  return (
    <footer className="flex h-12 shrink-0 items-center gap-5 border-t border-line bg-panel px-3">
      <div className="flex items-center gap-2">
        <button
          onClick={() => attempt(api.setMicMuted(!micMuted))}
          aria-label={micMuted ? "Unmute mic" : "Mute mic"}
          title={micMuted ? "Mic muted: click to unmute" : status.mic.name ?? "Microphone"}
          className={`grid size-8 place-items-center rounded-ctl transition-colors ${
            micMuted ? "bg-[#ff5a5f1f] text-bad" : micBroken ? "text-bad" : "text-muted hover:bg-hover hover:text-fg"
          }`}
        >
          {micMuted ? <MicrophoneSlash size={16} /> : <Microphone size={16} />}
        </button>
        <Meter value={levels.mic} muted={micMuted} className="w-20" />
      </div>

      <ArrowRight size={14} className="text-faint" aria-hidden />

      {notSetUp || callBroken ? (
        <button
          onClick={() => setView("settings")}
          className="flex h-8 items-center gap-1.5 rounded-ctl px-2 text-warn transition-colors hover:bg-hover"
        >
          <Warning size={15} />
          {notSetUp ? "Choose your virtual cable" : "Virtual cable unavailable"}
        </button>
      ) : (
        <div className="flex min-w-0 items-center gap-2" title="Everything here goes into the call">
          <span className="max-w-56 truncate text-muted">{status.call.name ?? "Virtual cable"}</span>
          <Meter value={levels.call} className="w-16" />
        </div>
      )}

      <div className="h-5 w-px bg-line" />

      <div className="flex items-center gap-2" title="What you hear on your headphones">
        <Headphones size={16} className={status.monitor.state === "error" ? "text-bad" : "text-muted"} />
        <Slider
          label="Headphones volume"
          value={monitor}
          max={1.5}
          onChange={setMonitor}
          onCommit={(v) => attempt(api.saveSettings({ ...snap.settings, monitor_volume: v }))}
          className="w-24"
        />
        <span className="w-9 font-mono text-[11px] text-faint tabular">{pct(monitor)}</span>
      </div>

      <div className="flex-1" />

      <button
        onClick={() => api.stopAll()}
        className="flex h-8 items-center gap-2 rounded-ctl border border-line-strong bg-raised pr-1.5 pl-2.5 transition-colors hover:bg-hover active:translate-y-px"
      >
        <Stop size={14} weight="fill" className="text-fg" />
        Stop all
        {stopKey && <Kbd combo={stopKey} small />}
      </button>
    </footer>
  );
}
