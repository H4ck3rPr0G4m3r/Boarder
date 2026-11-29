/**
 * Pointer-driven drag and drop for sounds (onto keys, onto pads, reordering pads).
 *
 * HTML5 drag and drop does not fire inside WebView2 while Tauri's file drop is enabled, and a
 * custom ghost looks better anyway. Drop targets are elements with `data-drop="..."`.
 */
import { create } from "zustand";

export type DragItem = { soundId: string; label: string; fromPad?: boolean };

type DragState = {
  item: DragItem | null;
  x: number;
  y: number;
  over: string | null;
};

export const useDrag = create<DragState>(() => ({ item: null, x: 0, y: 0, over: null }));

type DropHandler = (target: string, item: DragItem) => void;
let onDrop: DropHandler = () => {};
export const setDropHandler = (h: DropHandler) => {
  onDrop = h;
};

function targetAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y)?.closest("[data-drop]");
  return el?.getAttribute("data-drop") ?? null;
}

/**
 * Call from onPointerDown. The drag only starts after the pointer moves 5 px, so plain
 * clicks still click.
 */
export function beginDrag(e: React.PointerEvent, item: DragItem) {
  if (e.button !== 0) return;
  const sx = e.clientX;
  const sy = e.clientY;
  let started = false;
  const move = (ev: PointerEvent) => {
    if (!started) {
      if (Math.hypot(ev.clientX - sx, ev.clientY - sy) < 5) return;
      started = true;
      document.body.style.cursor = "grabbing";
    }
    useDrag.setState({ item, x: ev.clientX, y: ev.clientY, over: targetAt(ev.clientX, ev.clientY) });
  };
  const up = (ev: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("keydown", esc);
    document.body.style.cursor = "";
    if (started) {
      const t = targetAt(ev.clientX, ev.clientY);
      useDrag.setState({ item: null, over: null });
      if (t) onDrop(t, item);
      // Swallow the click that follows a drag (dispatched before any timer runs).
      const swallow = (c: MouseEvent) => c.stopPropagation();
      window.addEventListener("click", swallow, true);
      setTimeout(() => window.removeEventListener("click", swallow, true), 0);
    }
  };
  const esc = (ev: KeyboardEvent) => {
    if (ev.key === "Escape") {
      started = false;
      useDrag.setState({ item: null, over: null });
      window.removeEventListener("pointermove", move);
      document.body.style.cursor = "";
    }
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("keydown", esc);
}
