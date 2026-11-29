import { useEffect, useState } from "react";
import { ArrowLeft, ArrowRight, Check, Headphones, Microphone, Plugs, SpeakerHigh, ChatsCircle } from "@phosphor-icons/react";
import { api, type Settings } from "../lib/api";
import { attempt, useApp } from "../lib/store";
import { looksLikeCable, useDevices } from "./SettingsView";
import { Button, Meter, Modal, Select } from "./ui";

const STEPS = [
  { title: "Your microphone", icon: Microphone },
  { title: "The virtual cable", icon: Plugs },
  { title: "Your headphones", icon: Headphones },
  { title: "Discord and games", icon: ChatsCircle },
];

/** First run: pick devices, then the Discord settings that make sounds come through. */
export function Setup() {
  const open = useApp((s) => s.setupOpen);
  const snap = useApp((s) => s.snap);
  const levels = useApp((s) => s.levels);
  const { devices } = useDevices();
  const [step, setStep] = useState(0);

  const s = snap?.settings;
  const save = (patch: Partial<Settings>) => s && attempt(api.saveSettings({ ...s, ...patch }));
  const route = (patch: Partial<Settings["routing"]>) => s && save({ routing: { ...s.routing, ...patch } });

  // Pre-select the virtual cable if one is installed.
  useEffect(() => {
    if (!open || !s || s.routing.call || !devices) return;
    const cable = devices.outputs.find((o) => /virtual audio cable|line 1/i.test(o.name)) ?? devices.outputs.find((o) => looksLikeCable(o.name));
    if (cable) route({ call: cable.id });
  }, [open, devices]);

  if (!open || !snap || !s) return null;
  const finish = () => {
    save({ setup_done: true });
    useApp.getState().setSetupOpen(false);
  };
  const cables = devices?.outputs.filter((o) => looksLikeCable(o.name)) ?? [];
  const callName = snap.status.call.name ?? devices?.outputs.find((o) => o.id === s.routing.call)?.name;
  const Icon = STEPS[step].icon;

  return (
    <Modal label="Set up Boarder" onClose={finish} className="w-[580px]">
      <div className="flex gap-1.5 px-6 pt-5" aria-hidden>
        {STEPS.map((_, i) => (
          <span key={i} className={`h-1 flex-1 rounded-full transition-colors duration-300 ${i <= step ? "bg-accent" : "bg-line-strong"}`} />
        ))}
      </div>
      <div className="px-6 pt-6 pb-2">
        <div className="flex items-center gap-2.5 text-muted">
          <Icon size={17} />
          <span className="text-[12px]">
            Step {step + 1} of {STEPS.length}
          </span>
        </div>
        <h2 className="mt-1.5 text-[19px] font-semibold tracking-[-0.01em]">{STEPS[step].title}</h2>
      </div>

      <div className="min-h-[220px] px-6 py-3">
        {step === 0 && (
          <>
            <p className="text-muted">Boarder passes your mic through to the call, with your sounds mixed on top. Say something to check the meter.</p>
            <div className="mt-5 flex items-center gap-3">
              <Select
                label="Microphone"
                className="flex-1"
                value={s.routing.mic ?? ""}
                onChange={(v) => route({ mic: v || null, mic_enabled: true })}
                options={[{ value: "", label: "Windows default" }, ...(devices?.inputs ?? []).map((d) => ({ value: d.id, label: d.name }))]}
              />
            </div>
            <Meter value={levels.mic} className="mt-4 h-1.5 w-full" />
            {snap.status.mic.state === "error" && <p className="mt-3 text-bad">{snap.status.mic.error}</p>}
          </>
        )}

        {step === 1 && (
          <>
            <p className="text-muted">
              Boarder plays into the virtual cable; Discord or your game listens to the other end of it as your microphone.
            </p>
            {cables.length === 0 && devices && (
              <p className="mt-4 rounded-ctl border border-warn/30 bg-[#f5b84a12] px-3 py-2.5 text-warn">
                No virtual cable found. Install Virtual Audio Cable or VB-CABLE, then refresh devices in Settings.
              </p>
            )}
            <Select
              label="Virtual cable"
              className="mt-5 w-full"
              value={s.routing.call ?? ""}
              onChange={(v) => route({ call: v || null })}
              options={[
                { value: "", label: "Choose the cable's playback side" },
                ...cables.map((d) => ({ value: d.id, label: d.name })),
                ...(devices?.outputs ?? []).filter((o) => !looksLikeCable(o.name)).map((d) => ({ value: d.id, label: d.name })),
              ]}
            />
            <div className="mt-4 flex items-center gap-3">
              <span className="text-[12px] text-faint">Into the call</span>
              <Meter value={levels.call} className="h-1.5 flex-1" />
            </div>
            {snap.status.call.state === "error" && <p className="mt-3 text-bad">{snap.status.call.error}</p>}
          </>
        )}

        {step === 2 && (
          <>
            <p className="text-muted">You hear your own sounds and previews here. Your friends never hear previews.</p>
            <Select
              label="Headphones"
              className="mt-5 w-full"
              value={s.routing.monitor ?? ""}
              onChange={(v) => route({ monitor: v || null, monitor_enabled: true })}
              options={[{ value: "", label: "Windows default" }, ...(devices?.outputs ?? []).map((d) => ({ value: d.id, label: d.name }))]}
            />
            <Button className="mt-4" onClick={() => api.testCue()}>
              <SpeakerHigh size={15} />
              Play a test blip
            </Button>
          </>
        )}

        {step === 3 && (
          <ol className="flex flex-col gap-3.5">
            <Tip n={1}>
              In Discord, open <b>User Settings, Voice &amp; Video</b> and set <b>Input Device</b> to{" "}
              <b className="text-accent">{callName ? callName.replace(/^Line/, "the recording side of Line") : "your virtual cable"}</b>.
            </Tip>
            <Tip n={2}>
              Set <b>Noise Suppression</b> to <b>None</b>. Krisp treats sound effects as noise and removes them.
            </Tip>
            <Tip n={3}>
              Push-to-talk? Turn on the helper in Settings so Boarder holds your key while a sound plays. Voice activity just works.
            </Tip>
            <Tip n={4}>For in-game voice chat, pick the same cable as the game's microphone.</Tip>
          </ol>
        )}
      </div>

      <div className="flex items-center gap-2 border-t border-line px-6 py-4">
        {step > 0 ? (
          <Button variant="ghost" onClick={() => setStep(step - 1)}>
            <ArrowLeft size={14} />
            Back
          </Button>
        ) : (
          <Button variant="ghost" onClick={finish}>
            Skip setup
          </Button>
        )}
        <span className="flex-1" />
        {step < STEPS.length - 1 ? (
          <Button variant="primary" onClick={() => setStep(step + 1)}>
            Next
            <ArrowRight size={14} />
          </Button>
        ) : (
          <Button variant="primary" onClick={finish}>
            <Check size={14} />
            Done
          </Button>
        )}
      </div>
    </Modal>
  );
}

function Tip({ n, children }: { n: number; children: React.ReactNode }) {
  return (
    <li className="flex gap-3">
      <span className="grid size-6 shrink-0 place-items-center rounded-full bg-raised font-mono text-[11px] text-muted">{n}</span>
      <span className="pt-0.5 leading-relaxed text-muted [&_b]:font-medium [&_b]:text-fg">{children}</span>
    </li>
  );
}
