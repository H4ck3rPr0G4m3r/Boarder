import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowSquareOut, Check, CircleNotch, MagnifyingGlass, Play, Plus, Stop, Warning, X } from "@phosphor-icons/react";
import { api, errorText, type MarketItem, type MarketResults } from "../lib/api";
import { dur } from "../lib/format";
import { attempt, useApp, useLiveBoard } from "../lib/store";
import { Button } from "./ui";

const SOURCE: Record<string, string> = { myinstants: "MyInstants", freesound: "Freesound" };
const itemUrl = (i: MarketItem) => i.page_url ?? i.audio_url;
const itemKey = (i: MarketItem) => `${i.source}:${i.id}`;

export function MarketView() {
  const [query, setQuery] = useState("");
  const [shown, setShown] = useState(""); // the query the results belong to
  const [res, setRes] = useState<MarketResults | null>(null);
  const [page, setPage] = useState(1);
  const [loading, setLoading] = useState<"new" | "more" | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [moreFailed, setMoreFailed] = useState(false);
  const seq = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const sentinel = useRef<HTMLDivElement>(null);

  const run = async (q: string, p: number) => {
    const n = ++seq.current;
    setLoading(p === 1 ? "new" : "more");
    setFailed(null);
    setMoreFailed(false);
    try {
      const r = await api.marketSearch(q, p);
      if (n !== seq.current) return;
      setShown(q);
      setPage(p);
      if (p === 1) scroller.current?.scrollTo({ top: 0 });
      setRes((prev) => (p === 1 || !prev ? r : { ...r, items: dedupe([...prev.items, ...r.items]) }));
    } catch (e) {
      if (n !== seq.current) return;
      if (p === 1) setFailed(errorText(e));
      else setMoreFailed(true); // keep what is loaded; offer a retry at the bottom
    } finally {
      if (n === seq.current) setLoading(null);
    }
  };

  useEffect(() => {
    run("", 1);
    input.current?.focus();
    return () => {
      api.stopPreview().catch(() => {});
    };
  }, []);

  // Infinite scroll: load the next page when the end of the list comes within ~800 px.
  // Not after a failed page (that would retry in a loop); the user retries from the button.
  const canLoadMore = !!res?.has_more && !loading && !moreFailed;
  useEffect(() => {
    const root = scroller.current;
    const end = sentinel.current;
    if (!root || !end || !canLoadMore) return;
    const io = new IntersectionObserver(([e]) => e.isIntersecting && run(shown, page + 1), {
      root,
      rootMargin: "0px 0px 800px 0px",
    });
    io.observe(end);
    return () => io.disconnect();
  }, [canLoadMore, shown, page]);

  const fsNeedsKey = res?.errors.find((e) => e.needs_key);
  const hardErrors = res?.errors.filter((e) => !e.needs_key) ?? [];

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="px-6 pt-6 pb-4">
        <h1 className="text-[22px] leading-tight font-semibold tracking-[-0.02em]">Market</h1>
        <p className="mt-1.5 text-muted">Search MyInstants and Freesound. Previews play on your headphones only, never in the call.</p>
        <form
          className="relative mt-4 max-w-2xl"
          onSubmit={(e) => {
            e.preventDefault();
            run(query, 1);
          }}
        >
          <MagnifyingGlass size={17} className="absolute top-1/2 left-3.5 -translate-y-1/2 text-faint" />
          <input
            ref={input}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape" && query) {
                e.stopPropagation();
                setQuery("");
                run("", 1);
              }
            }}
            placeholder="bruh, vine boom, airhorn…"
            spellCheck={false}
            className="h-11 w-full rounded-card border border-line-strong bg-raised pr-24 pl-10 text-[14px] outline-none placeholder:text-faint focus:border-accent"
          />
          <button
            type="submit"
            className="absolute top-1/2 right-1.5 h-8 -translate-y-1/2 rounded-ctl bg-accent px-3.5 text-[13px] font-medium text-accent-ink transition-colors hover:bg-[#ff8b5c]"
          >
            Search
          </button>
        </form>
      </div>

      <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto px-6 pb-6">
        <div className="mb-3 flex min-h-5 flex-wrap items-center gap-x-4 gap-y-1">
          <span className="text-[12px] font-medium text-faint">
            {loading === "new" ? "Searching…" : shown ? `Results for “${shown}”` : "Trending on MyInstants"}
          </span>
          {fsNeedsKey && shown && (
            <button onClick={() => useApp.getState().setView("settings")} className="text-[12px] text-muted underline-offset-2 hover:text-fg hover:underline">
              Add a Freesound key to include Freesound results
            </button>
          )}
        </div>

        {hardErrors.map((e) => (
          <div key={e.source} className="mb-3 flex items-center gap-2 rounded-ctl border border-warn/30 bg-[#f5b84a12] px-3 py-2 text-warn">
            <Warning size={15} />
            {SOURCE[e.source] ?? e.source}: {e.message}
          </div>
        ))}
        {failed && (
          <div className="mb-3 flex items-center gap-2 rounded-ctl border border-bad/30 bg-[#ff5a5f12] px-3 py-2 text-bad">
            <Warning size={15} />
            {failed}
          </div>
        )}

        {loading === "new" ? (
          <Skeleton />
        ) : res && res.items.length === 0 ? (
          <div className="grid place-items-center py-20 text-center text-muted">
            <p className="text-[15px] text-fg">Nothing found for “{shown}”</p>
            <p className="mt-1">Try a shorter word, or the name of the meme instead of the quote.</p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-1.5 xl:grid-cols-2">
            {res?.items.map((it) => <Row key={itemKey(it)} item={it} />)}
          </div>
        )}

        {loading === "more" && (
          <div className="mt-1.5">
            <Skeleton count={4} />
          </div>
        )}
        {moreFailed && (
          <div className="mt-4 flex items-center justify-center gap-3 text-muted">
            <Warning size={15} className="text-warn" />
            Couldn't load more sounds.
            <Button onClick={() => run(shown, page + 1)}>Try again</Button>
          </div>
        )}
        {res && res.items.length > 0 && !res.has_more && !loading && (
          <p className="mt-6 text-center text-[12px] text-faint">That's everything{shown ? ` for “${shown}”` : ""}.</p>
        )}
        <div ref={sentinel} aria-hidden className="h-px" />
      </div>
    </div>
  );
}

function dedupe(items: MarketItem[]) {
  const seen = new Set<string>();
  return items.filter((i) => (seen.has(itemKey(i)) ? false : (seen.add(itemKey(i)), true)));
}

// One preview at a time across rows.
let currentPreview: string | null = null;
const listeners = new Set<() => void>();
function setPreview(k: string | null) {
  currentPreview = k;
  listeners.forEach((l) => l());
}
function usePreviewKey() {
  const [, force] = useState(0);
  useEffect(() => {
    const l = () => force((n) => n + 1);
    listeners.add(l);
    return () => void listeners.delete(l);
  }, []);
  return currentPreview;
}

function Row({ item }: { item: MarketItem }) {
  const board = useLiveBoard();
  const sounds = useApp((s) => s.snap?.sounds);
  const progress = useApp((s) => s.playing.preview);
  const previewKey = usePreviewKey();
  const [state, setState] = useState<"idle" | "loading" | "error">("idle");
  const [adding, setAdding] = useState(false);
  const mine = previewKey === itemKey(item);
  const playing = mine && progress !== undefined;
  const started = useRef(false);

  useEffect(() => {
    if (!mine) started.current = false;
    else if (progress !== undefined) started.current = true;
    else if (started.current) setPreview(null); // finished
  }, [mine, progress]);

  const existing = useMemo(() => sounds?.find((s) => s.source.url === itemUrl(item)), [sounds, item]);
  const onBoard = !!existing && !!board?.pads.includes(existing.id);

  const togglePreview = async () => {
    if (mine) {
      setPreview(null);
      api.stopPreview();
      return;
    }
    setPreview(itemKey(item));
    setState("loading");
    try {
      await api.marketPreview(item);
      setState("idle");
    } catch (e) {
      setState("error");
      setPreview(null);
      useApp.getState().toast("error", `${item.title}: ${errorText(e)}`);
    }
  };

  const add = async () => {
    if (!board) return;
    setAdding(true);
    const s = await attempt(api.marketAdd(item, board.id));
    setAdding(false);
    if (s) useApp.getState().toast("ok", `${s.name} added to ${board.name}`);
  };

  const meta = [SOURCE[item.source], item.duration ? dur(item.duration) : null, item.author, item.license].filter(Boolean);

  return (
    <div
      className={`group flex h-14 items-center gap-3 rounded-card border px-2.5 transition-colors duration-150 ${
        mine ? "border-accent/50 bg-raised" : "border-transparent bg-panel hover:border-line hover:bg-raised"
      }`}
    >
      <button
        onClick={togglePreview}
        aria-label={mine ? `Stop ${item.title}` : `Preview ${item.title}`}
        className="relative grid size-9 shrink-0 place-items-center rounded-full bg-hover text-fg transition-colors hover:bg-line-strong"
      >
        <svg className="absolute inset-0 -rotate-90" viewBox="0 0 36 36" aria-hidden>
          <circle
            cx="18"
            cy="18"
            r="16.5"
            fill="none"
            stroke="var(--color-accent)"
            strokeWidth="2"
            strokeDasharray={103.7}
            strokeDashoffset={103.7 * (1 - (playing ? progress! : 0))}
            className="transition-[stroke-dashoffset] duration-75"
          />
        </svg>
        {mine && state === "loading" ? (
          <CircleNotch size={15} className="animate-spin text-muted" />
        ) : mine ? (
          <Stop size={13} weight="fill" className="text-accent" />
        ) : state === "error" ? (
          <X size={14} className="text-bad" />
        ) : (
          <Play size={14} weight="fill" className="translate-x-px" />
        )}
      </button>
      <div className="min-w-0 flex-1">
        <div className={`truncate font-medium ${mine ? "text-accent" : ""}`}>{item.title}</div>
        <div className="truncate text-[11.5px] text-faint">{meta.join("  ·  ")}</div>
      </div>
      {item.page_url && (
        <button
          aria-label="Open source page"
          title="Open source page"
          onClick={() => api.openUrl(item.page_url!)}
          className="grid size-8 place-items-center rounded-ctl text-faint opacity-0 transition-opacity group-hover:opacity-100 hover:bg-hover hover:text-fg"
        >
          <ArrowSquareOut size={15} />
        </button>
      )}
      {onBoard ? (
        <span className="flex h-8 items-center gap-1.5 px-2 text-[12.5px] text-muted">
          <Check size={14} className="text-accent" />
          On board
        </span>
      ) : (
        <Button onClick={add} disabled={adding} className="w-[84px]">
          {adding ? <CircleNotch size={14} className="animate-spin" /> : <Plus size={14} />}
          Add
        </Button>
      )}
    </div>
  );
}

function Skeleton({ count = 12 }: { count?: number }) {
  return (
    <div className="grid grid-cols-1 gap-1.5 xl:grid-cols-2" aria-hidden>
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="flex h-14 items-center gap-3 rounded-card bg-panel px-2.5">
          <span className="size-9 animate-pulse rounded-full bg-hover" />
          <span className="flex-1">
            <span className="block h-3 animate-pulse rounded bg-hover" style={{ width: `${40 + ((i * 37) % 45)}%` }} />
            <span className="mt-2 block h-2.5 w-24 animate-pulse rounded bg-line" />
          </span>
          <span className="h-8 w-[84px] animate-pulse rounded-ctl bg-hover" />
        </div>
      ))}
    </div>
  );
}
