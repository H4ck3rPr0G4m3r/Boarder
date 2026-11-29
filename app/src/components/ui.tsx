import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { comboParts, captureHotkey } from "../lib/keys";
import { api } from "../lib/api";

type BtnVariant = "primary" | "subtle" | "ghost" | "danger";

const BTN: Record<BtnVariant, string> = {
  primary: "bg-accent text-accent-ink hover:bg-[#ff8b5c] active:bg-accent-dim font-medium",
  subtle: "bg-raised text-fg border border-line-strong hover:bg-hover",
  ghost: "text-muted hover:text-fg hover:bg-hover",
  danger: "text-bad hover:bg-[#ff5a5f1a]",
};

export function Button({
  variant = "subtle",
  className = "",
  children,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & { variant?: BtnVariant }) {
  return (
    <button
      {...rest}
      className={`inline-flex h-8 shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-ctl px-3 text-[13px] transition-[background-color,color,transform] duration-150 active:translate-y-px disabled:pointer-events-none disabled:opacity-40 ${BTN[variant]} ${className}`}
    >
      {children}
    </button>
  );
}

export function IconButton({
  label,
  className = "",
  children,
  active,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & { label: string; active?: boolean }) {
  return (
    <button
      {...rest}
      aria-label={label}
      title={label}
      className={`grid size-8 shrink-0 place-items-center rounded-ctl transition-colors duration-150 disabled:opacity-40 ${
        active ? "bg-hover text-fg" : "text-muted hover:bg-hover hover:text-fg"
      } ${className}`}
    >
      {children}
    </button>
  );
}

/** A hotkey as keycaps: Alt + 2 */
export function Kbd({ combo, dim, small }: { combo: string; dim?: boolean; small?: boolean }) {
  return (
    <span className={`inline-flex items-center gap-0.5 ${dim ? "opacity-60" : ""}`}>
      {comboParts(combo).map((p, i) => (
        <span
          key={i}
          className={`rounded-[4px] border border-line-strong bg-hover font-mono text-muted ${
            small ? "px-1 py-px text-[10px]" : "px-1.5 py-0.5 text-[11px]"
          }`}
        >
          {p}
        </span>
      ))}
    </span>
  );
}

export function Slider({
  value,
  min = 0,
  max = 1,
  step = 0.01,
  onChange,
  onCommit,
  label,
  className = "",
}: {
  value: number;
  min?: number;
  max?: number;
  step?: number;
  onChange: (v: number) => void;
  onCommit?: (v: number) => void;
  label: string;
  className?: string;
}) {
  const fill = `${((value - min) / (max - min)) * 100}%`;
  return (
    <input
      type="range"
      aria-label={label}
      className={`slider ${className}`}
      style={{ ["--fill" as string]: fill }}
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
      onPointerUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
      onKeyUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
    />
  );
}

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`relative h-5 w-9 shrink-0 rounded-full transition-colors duration-200 ${checked ? "bg-accent" : "bg-line-strong"}`}
    >
      <span
        className={`absolute top-0.5 left-0.5 size-4 rounded-full bg-fg shadow transition-transform duration-200 ease-[var(--ease-out-quint)] ${
          checked ? "translate-x-4" : ""
        }`}
      />
    </button>
  );
}

export function Select({
  value,
  onChange,
  options,
  label,
  className = "",
}: {
  value: string;
  onChange: (v: string) => void;
  options: { value: string; label: string }[];
  label: string;
  className?: string;
}) {
  return (
    <select
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      className={`select h-8 min-w-0 rounded-ctl border border-line-strong bg-raised pr-8 pl-2.5 text-[13px] text-fg outline-none hover:bg-hover focus-visible:border-accent ${className}`}
    >
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export function TextInput({ className = "", ...rest }: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      {...rest}
      spellCheck={false}
      className={`h-8 min-w-0 rounded-ctl border border-line-strong bg-raised px-2.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-accent ${className}`}
    />
  );
}

/** Horizontal level meter (0-1 linear peak, shown on a dB-ish scale). */
export function Meter({ value, className = "", muted }: { value: number; className?: string; muted?: boolean }) {
  const db = value > 0 ? 20 * Math.log10(value) : -90;
  const pos = Math.max(0, Math.min(1, (db + 54) / 54));
  return (
    <span className={`relative block h-1 overflow-hidden rounded-full bg-line ${className}`}>
      <span
        className={`absolute inset-y-0 left-0 w-full origin-left rounded-full transition-transform duration-75 ${
          muted ? "bg-faint" : db > -3 ? "bg-accent" : "bg-fg/80"
        }`}
        style={{ transform: `scaleX(${pos})` }}
      />
    </span>
  );
}

/** Click to record a hotkey. */
export function HotkeyInput({
  value,
  onChange,
  allowPlain,
  allowMouse,
  placeholder = "Not set",
  label,
}: {
  value: string | null;
  onChange: (v: string | null) => void;
  allowPlain?: boolean;
  allowMouse?: boolean;
  placeholder?: string;
  label: string;
}) {
  const [listening, setListening] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ref = useRef<HTMLButtonElement>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const listeningRef = useRef(listening);
  listeningRef.current = listening;

  // Mouse side buttons: the web view uses them for back/forward and may never report them,
  // so Rust watches for a physical press while this field is listening.
  useEffect(() => {
    if (!listening || !allowMouse) return;
    api.captureSideButton().then(
      (b) => {
        if (b && listeningRef.current) {
          onChangeRef.current(b);
          setError(null);
          setListening(false);
        }
      },
      () => {},
    );
    return () => {
      api.cancelCapture().catch(() => {});
    };
  }, [listening, allowMouse]);

  useEffect(() => {
    if (!listening) return;
    const key = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setListening(false);
      if ((e.key === "Backspace" || e.key === "Delete") && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        onChange(null);
        return setListening(false);
      }
      const c = captureHotkey(e, { allowPlain });
      if ("pending" in c) return;
      if ("error" in c) return setError(c.error);
      onChange(c.combo);
      setError(null);
      setListening(false);
    };
    // Fallback if the web view does report a side button (Rust usually swallows it first).
    const mouse = (e: MouseEvent) => {
      if (!allowMouse || (e.button !== 3 && e.button !== 4)) return;
      e.preventDefault();
      e.stopPropagation();
      onChange(e.button === 3 ? "Mouse4" : "Mouse5");
      setListening(false);
    };
    const blur = () => setListening(false);
    window.addEventListener("keydown", key, true);
    window.addEventListener("mousedown", mouse, true);
    const el = ref.current;
    el?.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("mousedown", mouse, true);
      el?.removeEventListener("blur", blur);
    };
  }, [listening, allowPlain, allowMouse, onChange]);
  return (
    <span className="inline-flex flex-col items-end gap-1">
      <button
        ref={ref}
        aria-label={label}
        onClick={() => {
          setError(null);
          setListening((l) => !l);
        }}
        className={`flex h-8 min-w-36 items-center justify-center rounded-ctl border px-2.5 text-[13px] transition-colors ${
          listening ? "border-accent bg-[#ff7a4514] text-fg" : "border-line-strong bg-raised hover:bg-hover"
        }`}
      >
        {listening ? (
          <span className="text-muted">Press keys{allowMouse ? " or a side button" : ""}…</span>
        ) : value ? (
          <Kbd combo={value} />
        ) : (
          <span className="text-faint">{placeholder}</span>
        )}
      </button>
      {error && <span className="text-[11px] text-warn">{error}</span>}
    </span>
  );
}

export function Modal({
  children,
  onClose,
  className = "",
  label,
}: {
  children: ReactNode;
  onClose: () => void;
  className?: string;
  label: string;
}) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  return createPortal(
    <div
      className="anim-fade fixed inset-0 z-40 grid place-items-center bg-[#07080acc] p-6"
      onPointerDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div role="dialog" aria-label={label} className={`anim-pop rounded-card border border-line-strong bg-panel shadow-2xl shadow-black/60 ${className}`}>
        {children}
      </div>
    </div>,
    document.body,
  );
}

export type MenuItem = { label: string; onClick: () => void; danger?: boolean; icon?: ReactNode; disabled?: boolean } | "sep";

/** Context menu at a screen position, kept inside the window. */
export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  useLayoutEffect(() => {
    const r = ref.current?.getBoundingClientRect();
    if (!r) return;
    setPos({ x: Math.min(x, window.innerWidth - r.width - 8), y: Math.min(y, window.innerHeight - r.height - 8) });
  }, [x, y]);
  useEffect(() => {
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      if (e.type === "pointerdown" && ref.current?.contains(e.target as Node)) return;
      onClose();
    };
    window.addEventListener("pointerdown", close, true);
    window.addEventListener("keydown", close);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", close, true);
      window.removeEventListener("keydown", close);
      window.removeEventListener("blur", onClose);
    };
  }, [onClose]);
  return createPortal(
    <div
      ref={ref}
      role="menu"
      className="anim-pop fixed z-50 min-w-48 rounded-card border border-line-strong bg-raised p-1 shadow-xl shadow-black/50"
      style={{ left: pos.x, top: pos.y }}
    >
      {items.map((it, i) =>
        it === "sep" ? (
          <div key={i} className="mx-1 my-1 h-px bg-line" />
        ) : (
          <button
            key={i}
            role="menuitem"
            disabled={it.disabled}
            onClick={() => {
              onClose();
              it.onClick();
            }}
            className={`flex h-8 w-full items-center gap-2.5 rounded-ctl px-2.5 text-left text-[13px] disabled:opacity-40 ${
              it.danger ? "text-bad hover:bg-[#ff5a5f1a]" : "text-fg hover:bg-hover"
            }`}
          >
            <span className="grid w-4 place-items-center text-muted">{it.icon}</span>
            {it.label}
          </button>
        ),
      )}
    </div>,
    document.body,
  );
}

export function useContextMenu() {
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const open = (e: React.MouseEvent, items: MenuItem[]) => {
    e.preventDefault();
    e.stopPropagation();
    setMenu({ x: e.clientX, y: e.clientY, items });
  };
  const node = menu ? <ContextMenu {...menu} onClose={() => setMenu(null)} /> : null;
  return { open, node };
}
