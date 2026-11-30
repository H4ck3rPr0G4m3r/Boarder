import { useEffect, useState, type ReactNode } from "react";
import { ArrowSquareOut, ArrowsClockwise, CheckCircle, FolderOpen, WarningCircle } from "@phosphor-icons/react";
import { api, type DeviceList, type DeviceStatus, type PttMode, type Settings } from "../lib/api";
import { pct } from "../lib/format";
import { attempt, useApp } from "../lib/store";
import { Button, HotkeyInput, Meter, Select, Slider, TextInput, Toggle } from "./ui";

export const looksLikeCable = (name: string) => /virtual audio cable|line \d|cable input|vb-audio|voicemeeter/i.test(name);

export function useDevices() {
  const [devices, setDevices] = useState<DeviceList | null>(null);
  const load = () => {
    api.devices().then(setDevices, () => setDevices({ inputs: [], outputs: [], default_input: null, default_output: null }));
  };
  useEffect(load, []);
  return { devices, reload: load };
}

export function SettingsView() {
  const snap = useApp((s) => s.snap);
  const levels = useApp((s) => s.levels);
  const { devices, reload } = useDevices();
  const [vol, setVol] = useState({ mic: 1, call: 0.8 });
  const [fsKey, setFsKey] = useState("");
  useEffect(() => {
    if (!snap) return;
    setVol({ mic: snap.settings.mic_volume, call: snap.settings.call_volume });
    setFsKey(snap.settings.freesound_key ?? "");
  }, [snap?.settings.mic_volume, snap?.settings.call_volume, snap?.settings.freesound_key]);
  if (!snap) return null;
  const s = snap.settings;
  const save = (patch: Partial<Settings>) => attempt(api.saveSettings({ ...s, ...patch }));
  const route = (patch: Partial<Settings["routing"]>) => save({ routing: { ...s.routing, ...patch } });

  const inputs = devices?.inputs ?? [];
  const outputs = devices?.outputs ?? [];
  const cables = outputs.filter((o) => looksLikeCable(o.name));

  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto max-w-3xl px-6 pt-6 pb-16">
        <h1 className="text-[22px] leading-tight font-semibold tracking-[-0.02em]">Settings</h1>

        <Section
          title="Audio"
          aside={
            <Button variant="ghost" onClick={reload}>
              <ArrowsClockwise size={14} />
              Refresh devices
            </Button>
          }
        >
          <Row label="Microphone" hint="Your real mic. It goes into the virtual cable together with your sounds.">
            <div className="flex items-center gap-3">
              <Toggle label="Use microphone" checked={s.routing.mic_enabled} onChange={(v) => route({ mic_enabled: v })} />
              <Select
                label="Microphone"
                className="w-72"
                value={s.routing.mic ?? ""}
                onChange={(v) => route({ mic: v || null })}
                options={[{ value: "", label: "Windows default" }, ...inputs.map((d) => ({ value: d.id, label: d.name }))]}
              />
            </div>
          </Row>
          <DeviceLine status={snap.status.mic} enabled={s.routing.mic_enabled} />

          <Row
            label="Virtual cable"
            hint="Where the call hears you. In Discord, pick the matching cable as your input device."
          >
            <Select
              label="Virtual cable output"
              className="w-[22.75rem]"
              value={s.routing.call ?? ""}
              onChange={(v) => route({ call: v || null })}
              options={[
                { value: "", label: "Not set" },
                ...cables.map((d) => ({ value: d.id, label: d.name })),
                ...outputs.filter((o) => !looksLikeCable(o.name)).map((d) => ({ value: d.id, label: d.name })),
              ]}
            />
          </Row>
          <DeviceLine status={snap.status.call} enabled={!!s.routing.call} offText="Pick the virtual cable's playback side (e.g. Line 1)." />

          <Row label="Headphones" hint="Where you hear your own sounds and previews.">
            <div className="flex items-center gap-3">
              <Toggle label="Play sounds on headphones" checked={s.routing.monitor_enabled} onChange={(v) => route({ monitor_enabled: v })} />
              <Select
                label="Headphones"
                className="w-72"
                value={s.routing.monitor ?? ""}
                onChange={(v) => route({ monitor: v || null })}
                options={[{ value: "", label: "Windows default" }, ...outputs.map((d) => ({ value: d.id, label: d.name }))]}
              />
            </div>
          </Row>
          <DeviceLine status={snap.status.monitor} enabled={s.routing.monitor_enabled} />
        </Section>

        <Section title="Levels">
          <Row label="Mic into the call">
            <LevelControl
              value={vol.mic}
              max={2}
              onChange={(v) => setVol({ ...vol, mic: v })}
              onCommit={(v) => save({ mic_volume: v })}
              meter={levels.mic}
            />
          </Row>
          <Row label="Sounds into the call" hint="Friends hear sounds this loud. Each sound is also levelled on import.">
            <LevelControl
              value={vol.call}
              max={2}
              onChange={(v) => setVol({ ...vol, call: v })}
              onCommit={(v) => save({ call_volume: v })}
              meter={levels.call}
            />
          </Row>
        </Section>

        <Section title="Global keys" sub="These work on every board, even while a game is focused.">
          <Row label="Stop all sounds">
            <HotkeyInput label="Stop all sounds" allowPlain value={s.keys.stop_all} onChange={(v) => save({ keys: { ...s.keys, stop_all: v } })} />
          </Row>
          <Row label="Next board">
            <HotkeyInput label="Next board" value={s.keys.next_board} onChange={(v) => save({ keys: { ...s.keys, next_board: v } })} />
          </Row>
          <Row label="Previous board">
            <HotkeyInput label="Previous board" value={s.keys.prev_board} onChange={(v) => save({ keys: { ...s.keys, prev_board: v } })} />
          </Row>
          <Row label="Mute / unmute mic">
            <HotkeyInput label="Mute mic" value={s.keys.mic_mute} onChange={(v) => save({ keys: { ...s.keys, mic_mute: v } })} />
          </Row>
          <Row label="Blip when the board changes" hint="A short sound on your headphones only.">
            <Toggle label="Board switch blip" checked={s.board_cue} onChange={(v) => save({ board_cue: v })} />
          </Row>
        </Section>

        <Section title="Push-to-talk" sub="With push-to-talk, the call only hears the cable while your key is held. Pick how Boarder handles that.">
          <Row label="Use push-to-talk">
            <Toggle label="Push-to-talk" checked={s.ptt_enabled} onChange={(v) => save({ ptt_enabled: v })} />
          </Row>
          <Row
            label="How"
            hint={
              s.ptt_mode === "gate"
                ? "Set Discord or the game (Valorant too) to open mic or voice activity. Boarder lets your mic through only while you hold the key; sounds always go through."
                : s.ptt_mode === "queue"
                  ? "Keep push-to-talk in Discord or the game (Valorant too). A sound key queues the sound, and it plays the next time you press your push-to-talk key. Press a queued sound again to take it back out."
                  : "Boarder presses your push-to-talk key while a sound plays. Works with Discord. Valorant and other kernel anti-cheat games ignore it, so use the other option there."
            }
          >
            <Select
              label="Push-to-talk mode"
              className="w-72"
              value={s.ptt_mode ?? "press"}
              onChange={(v) => save({ ptt_mode: v as PttMode })}
              options={[
                { value: "gate", label: "Boarder does push-to-talk (any game)" },
                { value: "queue", label: "Play on my next push-to-talk (any game)" },
                { value: "press", label: "Press my key while a sound plays" },
              ]}
            />
          </Row>
          <Row label="Push-to-talk key" hint="A keyboard key or a mouse side button. The same key you hold to talk.">
            <HotkeyInput
              label="Push-to-talk key"
              allowPlain
              allowMouse
              value={s.ptt_key}
              onChange={(v) => save({ ptt_key: v })}
              placeholder="Pick a key"
            />
          </Row>
        </Section>

        <Section title="Market">
          <Row
            label="Freesound API key"
            hint={snap.builtinFreesound ? "Optional: this build has a key built in. Yours takes priority." : "Needed for Freesound results. Free, takes a minute."}
          >
            <div className="flex items-center gap-2">
              <TextInput
                type="password"
                value={fsKey}
                onChange={(e) => setFsKey(e.target.value)}
                onBlur={() => fsKey !== (s.freesound_key ?? "") && save({ freesound_key: fsKey.trim() || null })}
                placeholder="Paste your key"
                className="w-56 font-mono"
              />
              <Button variant="ghost" onClick={() => api.openUrl("https://freesound.org/apiv2/apply/")}>
                Get one
                <ArrowSquareOut size={13} />
              </Button>
            </div>
          </Row>
        </Section>

        <Section title="General">
          <Row label="Start with Windows" hint="Boarder starts in the tray, ready with your hotkeys.">
            <Toggle label="Start with Windows" checked={s.start_with_windows} onChange={(v) => save({ start_with_windows: v })} />
          </Row>
          <Row label="Sound files">
            <Button onClick={() => api.openSoundsFolder()}>
              <FolderOpen size={15} />
              Open folder
            </Button>
          </Row>
          <Row label="Setup guide" hint="Devices and Discord settings, step by step.">
            <Button onClick={() => useApp.getState().setSetupOpen(true)}>Run again</Button>
          </Row>
        </Section>

        <p className="mt-10 text-[12px] text-faint">Boarder {snap.version}. Free, no ads, no account.</p>
      </div>
    </div>
  );
}

function Section({ title, sub, aside, children }: { title: string; sub?: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="mt-9">
      <div className="flex items-end justify-between gap-4 border-b border-line pb-2.5">
        <div>
          <h2 className="text-[14px] font-semibold">{title}</h2>
          {sub && <p className="mt-0.5 text-muted">{sub}</p>}
        </div>
        {aside}
      </div>
      <div className="flex flex-col">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex min-h-14 items-center justify-between gap-6 py-2.5">
      <div className="min-w-0">
        <div>{label}</div>
        {hint && <div className="mt-0.5 max-w-sm text-[12px] leading-snug text-faint">{hint}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function DeviceLine({ status, enabled, offText }: { status: DeviceStatus; enabled: boolean; offText?: string }) {
  if (!enabled) return offText ? <p className="-mt-1 mb-1 text-[12px] text-warn">{offText}</p> : null;
  if (status.state === "ok")
    return (
      <p className="-mt-1 mb-1 flex items-center gap-1.5 text-[12px] text-faint">
        <CheckCircle size={13} weight="fill" className="text-muted" />
        Running on {status.name}
      </p>
    );
  if (status.state === "error")
    return (
      <p className="-mt-1 mb-1 flex items-center gap-1.5 text-[12px] text-bad">
        <WarningCircle size={13} weight="fill" />
        {status.name ? `${status.name}: ` : ""}
        {status.error}. Retrying automatically.
      </p>
    );
  return null;
}

function LevelControl({
  value,
  max,
  onChange,
  onCommit,
  meter,
}: {
  value: number;
  max: number;
  onChange: (v: number) => void;
  onCommit: (v: number) => void;
  meter: number;
}) {
  return (
    <div className="flex items-center gap-3">
      <Meter value={meter} className="w-24" />
      <Slider label="Level" value={value} max={max} onChange={onChange} onCommit={onCommit} className="w-44" />
      <span className="w-10 text-right font-mono text-[12px] text-muted tabular">{pct(value)}</span>
    </div>
  );
}
