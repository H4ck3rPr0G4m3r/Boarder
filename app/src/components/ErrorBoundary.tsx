import { Component, type ErrorInfo, type ReactNode } from "react";
import { ArrowClockwise, WarningCircle } from "@phosphor-icons/react";

/**
 * Last line of defence: a render error shows this instead of a blank window. Sounds and
 * hotkeys live in Rust and keep working; reloading the window recovers the UI.
 */
export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("UI crashed:", error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="grid h-full place-items-center bg-bg p-8" data-tauri-drag-region>
        <div className="flex max-w-md flex-col items-center text-center">
          <WarningCircle size={30} className="text-warn" />
          <h1 className="mt-3 text-[16px] font-semibold">This window hit a problem</h1>
          <p className="mt-1.5 text-muted">Your sounds and hotkeys keep working. Reload the window to continue.</p>
          <pre className="mt-4 max-h-28 w-full overflow-auto rounded-ctl border border-line bg-panel px-3 py-2 text-left font-mono text-[11px] whitespace-pre-wrap text-faint select-text">
            {error.message}
          </pre>
          <button
            onClick={() => location.reload()}
            className="mt-5 inline-flex h-8 items-center gap-1.5 rounded-ctl bg-accent px-3 font-medium text-accent-ink hover:bg-[#ff8b5c]"
          >
            <ArrowClockwise size={14} />
            Reload window
          </button>
        </div>
      </div>
    );
  }
}
