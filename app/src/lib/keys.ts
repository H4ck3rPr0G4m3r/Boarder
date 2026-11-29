/**
 * Hotkeys in the engine's syntax ("Alt+2", "Ctrl+Shift+F", "Num7", "F14", "Pause") and the
 * physical keyboard drawn in the Keys view.
 *
 * Letters and digits come from the Windows virtual key (event.keyCode), not event.code, so a
 * Hungarian/German QWERTZ keyboard binds the key labelled Z when you press Z.
 */
import { useEffect, useState } from "react";

const NAMED: Record<string, string> = {
  Home: "Home",
  End: "End",
  Insert: "Insert",
  Delete: "Delete",
  Pause: "Pause",
  PrintScreen: "PrintScreen",
  ScrollLock: "ScrollLock",
  PageUp: "PageUp",
  PageDown: "PageDown",
  NumpadAdd: "NumAdd",
  NumpadSubtract: "NumSubtract",
  NumpadMultiply: "NumMultiply",
  NumpadDivide: "NumDivide",
  NumpadDecimal: "NumDecimal",
  Space: "Space",
  CapsLock: "CapsLock",
  Tab: "Tab",
};

const MODIFIERS = new Set(["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"]);

export type Capture = { combo: string } | { error: string } | { pending: true };

export function keyName(e: KeyboardEvent): string | null {
  const code = e.code;
  let m = /^F([1-9]|1[0-9]|2[0-4])$/.exec(code);
  if (m) return code;
  m = /^Numpad([0-9])$/.exec(code);
  if (m) return `Num${m[1]}`;
  if (NAMED[code]) return NAMED[code];
  const vk = e.keyCode;
  if (vk >= 65 && vk <= 90) return String.fromCharCode(vk);
  if (vk >= 48 && vk <= 57) return String.fromCharCode(vk);
  return null;
}

export function captureHotkey(e: KeyboardEvent, opts: { allowPlain?: boolean } = {}): Capture {
  if (MODIFIERS.has(e.code)) return { pending: true };
  const key = keyName(e);
  if (!key) return { error: `${e.key === " " ? "Space" : e.key || e.code} can't be used` };
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean) as string[];
  if (!opts.allowPlain && mods.length === 0 && /^[A-Z0-9]$/.test(key)) {
    return { error: `Add Ctrl, Alt or Shift to use ${key}` };
  }
  return { combo: [...mods, key].join("+") };
}

export const comboParts = (combo: string) => combo.split("+").filter(Boolean);

/** "alt+2" and "Alt+2" are the same key (matches the backend's canonical form). */
export function canonical(combo: string): string {
  const order = ["Ctrl", "Alt", "Shift", "Win"];
  const parts = comboParts(combo);
  const mods = parts
    .slice(0, -1)
    .map((p) => order.find((o) => o.toLowerCase() === p.toLowerCase()) ?? p)
    .sort((a, b) => order.indexOf(a) - order.indexOf(b));
  const key = parts[parts.length - 1] ?? "";
  return [...new Set(mods), key.length === 1 ? key.toUpperCase() : key].join("+");
}

export function layerOf(combo: string): "Plain" | "Ctrl" | "Alt" | "Shift" | "Mixed" {
  const mods = comboParts(combo).slice(0, -1);
  if (mods.length === 0) return "Plain";
  if (mods.length > 1) return "Mixed";
  return mods[0] as "Ctrl" | "Alt" | "Shift";
}

// ---- physical keyboard ----------------------------------------------------------------------

export type KeyDef = { code: string; w?: number; h?: number; fixed?: string };

export const MAIN_ROWS: KeyDef[][] = [
  [
    { code: "Backquote" },
    ...[1, 2, 3, 4, 5, 6, 7, 8, 9, 0].map((d) => ({ code: `Digit${d}` })),
    { code: "Minus" },
    { code: "Equal" },
  ],
  [..."QWERTYUIOP".split("").map((c) => ({ code: `Key${c}` })), { code: "BracketLeft" }, { code: "BracketRight" }],
  [..."ASDFGHJKL".split("").map((c) => ({ code: `Key${c}` })), { code: "Semicolon" }, { code: "Quote" }, { code: "Backslash" }],
  [
    { code: "IntlBackslash" },
    ..."ZXCVBNM".split("").map((c) => ({ code: `Key${c}` })),
    { code: "Comma" },
    { code: "Period" },
    { code: "Slash" },
  ],
];

/** Row offsets (in key units) that give the staggered look. */
export const ROW_INDENT = [0, 0.5, 0.75, 0.25];

export const NUMPAD: KeyDef[][] = [
  [{ code: "NumpadDivide", fixed: "NumDivide" }, { code: "NumpadMultiply", fixed: "NumMultiply" }, { code: "NumpadSubtract", fixed: "NumSubtract" }],
  [{ code: "Numpad7", fixed: "Num7" }, { code: "Numpad8", fixed: "Num8" }, { code: "Numpad9", fixed: "Num9" }],
  [{ code: "Numpad4", fixed: "Num4" }, { code: "Numpad5", fixed: "Num5" }, { code: "Numpad6", fixed: "Num6" }],
  [{ code: "Numpad1", fixed: "Num1" }, { code: "Numpad2", fixed: "Num2" }, { code: "Numpad3", fixed: "Num3" }],
  [{ code: "Numpad0", fixed: "Num0", w: 2 }, { code: "NumpadDecimal", fixed: "NumDecimal" }],
];
export const NUMPAD_SIDE: KeyDef = { code: "NumpadAdd", fixed: "NumAdd" };

const US: Record<string, string> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Semicolon: ";",
  Quote: "'",
  Backslash: "\\",
  IntlBackslash: "\\",
  Comma: ",",
  Period: ".",
  Slash: "/",
};

function usLabel(code: string): string {
  const m = /^(Key|Digit)(.)$/.exec(code);
  if (m) return m[2].toLowerCase();
  return US[code] ?? "";
}

type LayoutMap = Map<string, string>;
let layoutPromise: Promise<LayoutMap | null> | null = null;

function loadLayout(): Promise<LayoutMap | null> {
  if (!layoutPromise) {
    const kb = (navigator as unknown as { keyboard?: { getLayoutMap?: () => Promise<LayoutMap> } }).keyboard;
    layoutPromise = kb?.getLayoutMap ? kb.getLayoutMap().catch(() => null) : Promise.resolve(null);
  }
  return layoutPromise;
}

/** Label printed on each physical key for the user's keyboard layout. */
export function useKeyLabels(): (code: string) => string {
  const [map, setMap] = useState<LayoutMap | null>(null);
  useEffect(() => {
    loadLayout().then(setMap);
  }, []);
  return (code: string) => map?.get(code) ?? usLabel(code);
}

/** The hotkey name for a key with a given label, or null if it can't be a hotkey. */
export function bindableName(def: KeyDef, label: string): string | null {
  if (def.fixed) return def.fixed;
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(def.code)) return def.code;
  const l = label.toUpperCase();
  return /^[A-Z0-9]$/.test(l) ? l : null;
}

export function comboFor(layer: "Plain" | "Ctrl" | "Alt" | "Shift", name: string): string {
  return layer === "Plain" ? name : `${layer}+${name}`;
}
