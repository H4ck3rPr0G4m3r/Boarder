/** 0.8 -> "0.8s", 75 -> "1:15" */
export function dur(s: number): string {
  if (!isFinite(s) || s <= 0) return "0.0s";
  if (s < 10) return `${s.toFixed(1)}s`;
  if (s < 60) return `${Math.round(s)}s`;
  const m = Math.floor(s / 60);
  return `${m}:${String(Math.round(s % 60)).padStart(2, "0")}`;
}

/** Precise time for the trim editor: "1:02.35" or "2.35" */
export function stamp(s: number): string {
  const m = Math.floor(s / 60);
  const rest = (s % 60).toFixed(2).padStart(5, "0");
  return m > 0 ? `${m}:${rest}` : (s % 60).toFixed(2);
}

export const pct = (v: number) => `${Math.round(v * 100)}%`;

export const SOURCE_LABEL: Record<string, string> = {
  myinstants: "MyInstants",
  freesound: "Freesound",
  file: "Imported",
  clip: "From a clip",
};
