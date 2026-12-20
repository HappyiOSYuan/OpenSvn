import { computed, onBeforeUnmount, reactive, ref, watch, type Ref } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { historySearch, onHistorySearchBatch, svnCancel, toCommandError } from "../api/svn";
import type { CommandError, HistoryField, HistoryHit, HistoryRange, HistorySearchResult } from "../api/types";
import { useAccessStore } from "../stores/access";
import { DAYS_RANGE, useHistoryStore } from "../stores/history";

export type SearchField = "all" | "message" | "author" | "path";

/**
 * The history page's one search box (handoff 5.3): message, author, path and revision number in one query.
 * A complete cache searches on this computer; without one the log is read from the server and filtered
 * as it streams in (newest first). Changing the query, the time range or the author starts a new search.
 */
export function useHistorySearch(opts: { path: Ref<string>; enabled: Ref<boolean>; headRev: Ref<number | null> }) {
  const hs = useHistoryStore();
  const access = useAccessStore();
  const field = ref<SearchField>("all");
  const query = computed(() => hs.search.trim());
  const active = computed(() => opts.enabled.value && query.value.length > 0);

  const phase = ref<"idle" | "loading" | "more" | "done" | "error">("idle");
  const hits = ref<HistoryHit[]>([]);
  const result = ref<HistorySearchResult | null>(null);
  const error = ref<CommandError | null>(null);
  /** The server search has read down to this revision. */
  const scannedRev = ref<number | null>(null);
  const scanned = ref(0);
  const complete = ref(true);
  let token = 0;
  let searchId = "";
  let off: (() => void) | null = null;

  const source = computed(() => result.value?.source ?? (phase.value === "loading" ? (access.cacheComplete(opts.path.value) ? "cache" : "server") : null));
  const shown = computed(() => (hs.author ? hits.value.filter((h) => h.author === hs.author) : hits.value));
  const outside = computed(() => result.value?.outside_range ?? 0);
  const revQuery = computed(() => result.value?.revision_query ?? (/^r?(\d+)$/i.exec(query.value) ? Number(/^r?(\d+)$/i.exec(query.value)![1]) : null));
  /** The revision typed is not among the hits: offer to open it from the repository root. */
  const jump = computed(() => (revQuery.value != null && phase.value !== "loading" && !hits.value.some((h) => h.revision === revQuery.value) ? revQuery.value : null));
  const progress = computed(() => {
    const head = opts.headRev.value;
    if (phase.value !== "loading" && phase.value !== "more") return null;
    if (source.value !== "server" || !head || scannedRev.value == null) return null;
    return Math.max(0, Math.min(100, Math.round(((head - scannedRev.value) / head) * 100)));
  });
  const hasMore = computed(() => (result.value?.source === "cache" ? hits.value.length < (result.value.total ?? 0) : !complete.value && phase.value === "done"));

  function range(): HistoryRange {
    if (hs.days === DAYS_RANGE) return { from_date: hs.from || undefined, to_date: hs.to || undefined };
    return hs.days ? { since_days: hs.days } : {};
  }
  const fields = (): HistoryField[] => (field.value === "all" ? [] : field.value === "message" ? ["message"] : field.value === "author" ? ["author"] : ["path"]);

  async function cancelRunning() {
    token++;
    off?.();
    off = null;
    if (phase.value === "loading" || phase.value === "more") {
      try {
        await svnCancel("history_search");
      } catch {
        /* it ends on its own */
      }
    }
  }

  async function run(more = false) {
    if (!active.value || !opts.path.value) return;
    if (!more) await cancelRunning();
    const my = ++token;
    searchId = `hs-${Date.now()}-${my}`;
    const path = opts.path.value;
    const prev = hits.value;
    const wasCache = result.value?.source === "cache";
    if (!more) {
      hits.value = [];
      result.value = null;
      scannedRev.value = null;
      scanned.value = 0;
      complete.value = false;
    }
    phase.value = more ? "more" : "loading";
    error.value = null;
    off?.();
    off = await onHistorySearchBatch((b) => {
      if (my !== token || b.search_id !== searchId) return;
      const seen = new Set(hits.value.map((h) => h.revision));
      hits.value = [...hits.value, ...b.hits.filter((h) => !seen.has(h.revision))];
      scannedRev.value = b.scanned_rev;
      scanned.value = b.scanned;
    });
    try {
      const r = more && !wasCache && scannedRev.value != null ? { ...range(), to_rev: Math.max(1, scannedRev.value - 1) } : range();
      const res = await runWithAuth((c) =>
        historySearch(path, query.value, { fields: fields(), range: r, limit: 50, offset: more && wasCache ? prev.length : 0, scope: "path", searchId, credentials: c }),
      );
      if (my !== token) return;
      result.value = res;
      if (res.source === "cache") hits.value = more ? [...prev, ...res.hits.filter((h) => !prev.some((p) => p.revision === h.revision))] : res.hits;
      else {
        const seen = new Set(hits.value.map((h) => h.revision));
        hits.value = [...hits.value, ...res.hits.filter((h) => !seen.has(h.revision))];
      }
      complete.value = res.complete;
      scannedRev.value = res.scanned_rev ?? scannedRev.value;
      scanned.value = (more && res.source === "server" ? scanned.value : 0) + res.scanned;
      phase.value = "done";
      void access.loadCache(path);
    } catch (e) {
      if (my !== token) return;
      const err = toCommandError(e);
      if (err.kind === "cancelled") return;
      error.value = err;
      phase.value = "error";
    } finally {
      if (my === token) {
        off?.();
        off = null;
      }
    }
  }

  function loadMore() {
    if (phase.value === "done" && hasMore.value) void run(true);
  }
  function reset() {
    void cancelRunning();
    phase.value = "idle";
    hits.value = [];
    result.value = null;
    error.value = null;
  }

  let debounce = 0;
  watch(
    () => [active.value, query.value, opts.path.value, field.value, hs.days, hs.from, hs.to] as const,
    ([on]) => {
      window.clearTimeout(debounce);
      if (!on) return reset();
      debounce = window.setTimeout(() => void run(false), 60);
    },
    { immediate: true },
  );
  // 缓存好了：这次搜索自动在本机重新跑一遍
  watch(
    () => access.cacheComplete(opts.path.value),
    (ok) => {
      if (ok && active.value && result.value?.source !== "cache") void run(false);
    },
  );
  onBeforeUnmount(() => {
    window.clearTimeout(debounce);
    void cancelRunning();
  });

  return reactive({ field, active, phase, hits, shown, result, error, source, scannedRev, scanned, complete, outside, revQuery, jump, progress, hasMore, run, loadMore, query });
}
