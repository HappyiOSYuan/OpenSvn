import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import {
  onSvnProgress,
  svnCleanup,
  svnDiffStats,
  svnIncomingCount,
  svnIncomingLog,
  svnInfo,
  svnStatus,
  svnStatusCached,
  svnStatusFast,
  svnUpdate,
  svnUpdateWithChoices,
  onWcStatusDelta,
  toCommandError,
  wcUnwatch,
  wcWatch,
} from "../api/svn";
import type { CommandError, PreflightChoice, SvnStatus, UpdateChoicesResult, UpdateResult, WcStatusDelta } from "../api/types";
import { categoryOf, isCommitable, mergeDelta } from "../utils/wc";
import { isSshKind, sshShort } from "../utils/access";
import { useAccessStore } from "./access";
import { usePodStore } from "./pod";
import { useSettingsStore } from "./settings";
import { useToastStore } from "./toast";
import { useTransferStore } from "./transfer";
import { summarize, useWorkspaceStore } from "./workspace";
import { t } from "../i18n";

export interface WcSnapshot {
  items: SvnStatus[];
  /** +/- per file; arrives after the list (the whole-tree diff is slower than status). */
  stats: Record<string, { added: number; removed: number }>;
  /** Working copy revision (the base of the diff). */
  revision: number | null;
  incoming: { count: number; files?: number; head: number; author: string; both?: number } | null;
  /**
   * Set by a live-refresh delta: the paths it changed. A full status leaves it unset. The pages
   * reload the open diff only when it is a full status or its file is in this list.
   */
  touched?: string[];
  /** Shown from the disk cache; the real status is still running. */
  fromCache?: boolean;
}

/** Status data per working copy, shared by the workspace and commit pages. Kept in memory only. */
export const useWcStore = defineStore("wc", () => {
  const snaps = ref<Record<string, WcSnapshot>>({});
  const phase = ref<Record<string, "idle" | "loading" | "refreshing">>({});
  const errors = ref<Record<string, CommandError | null>>({});
  const seqs: Record<string, number> = {};
  /** Working copies the backend is watching. */
  const watched = new Set<string>();
  /** Deltas that arrived while a full status ran; applied again over its result (it may predate them). */
  const queued: Record<string, WcStatusDelta[] | undefined> = {};
  const statsTimers: Record<string, number> = {};
  let listening = false;

  // ---- update (svn update) ----
  const updating = ref<{ path: string; filesDone: number; target?: number } | null>(null);
  /** The banner after an update: shown on the workspace page. */
  const updateResult = ref<{ path: string; result: UpdateResult; closed: boolean; kind?: "upto" | "latest" | "choices"; choices?: UpdateChoicesResult } | null>(null);

  /** 更新失败的原因：状态舱「查看原因」打开工作区里的对话框。 */
  const updateFail = ref<{ path: string; message: string; open: boolean } | null>(null);
  const NET_RE = /E170013|E731001|E670002|E670003|E670008|Unable to connect|No such host|timed out|nodename nor servname/i;

  const snap = (path: string | null | undefined) => (path ? snaps.value[path] ?? null : null);
  const busy = (path: string | null | undefined) => (path ? phase.value[path] ?? "idle" : "idle");

  async function refresh(path: string, opts: { quiet?: boolean } = {}): Promise<void> {
    const seq = (seqs[path] = (seqs[path] ?? 0) + 1);
    const hadSnap = !!snaps.value[path];
    if (!(opts.quiet && hadSnap)) phase.value[path] = hadSnap ? "refreshing" : "loading";
    queued[path] = [];
    try {
      // Watch first, so a change made while the full status runs is not lost.
      await startWatch(path);
      const request = Promise.all([svnStatus(path), svnInfo(path).catch(() => null)]);
      request.catch(() => undefined);
      if (!hadSnap) {
        // The last full status from disk: the list shows and works at once, the real one corrects it.
        const cached = await svnStatusCached(path).catch(() => null);
        if (seqs[path] === seq && cached && !snaps.value[path]) {
          snaps.value[path] = { items: cached.items, stats: {}, revision: null, incoming: null, fromCache: true };
          phase.value[path] = "refreshing";
          const ws = useWorkspaceStore();
          ws.meta[path] = { ...(ws.meta[path] ?? { incoming: 0 }), ...summarize(cached.items) };
        }
      }
      if (!hadSnap) {
        // wc.db candidates, asked of svn: the tracked changes show before the full status ends.
        let fullDone = false;
        void request.then(() => (fullDone = true), () => (fullDone = true));
        const fast = await svnStatusFast(path).catch(() => null);
        if (fast && !fullDone && seqs[path] === seq) {
          const base = snaps.value[path]?.items ?? [];
          const back = new Set(fast.items.map((s) => s.path));
          const queried = new Set(fast.queried);
          const remove = base.filter((s) => queried.has(s.path) && !back.has(s.path)).map((s) => s.path);
          const items = mergeDelta(base, { upsert: fast.items, remove, full: false });
          snaps.value[path] = { items, stats: {}, revision: null, incoming: null, fromCache: true };
          phase.value[path] = "refreshing";
          const ws = useWorkspaceStore();
          ws.meta[path] = { ...(ws.meta[path] ?? { incoming: 0 }), ...summarize(items) };
        }
      }
      const [fresh, info] = await request;
      if (seqs[path] !== seq) return;
      const prev = snaps.value[path];
      let items = fresh;
      for (const d of queued[path] ?? []) items = mergeDelta(items, d);
      snaps.value[path] = {
        items,
        stats: prev?.stats ?? {},
        revision: info?.revision ?? prev?.revision ?? null,
        incoming: prev?.incoming ?? null,
      };
      errors.value[path] = null;
      const ws = useWorkspaceStore();
      ws.meta[path] = { ...(ws.meta[path] ?? { incoming: 0 }), ...summarize(items) };
      void loadStats(path, seq);
      void loadIncoming(path, seq);
    } catch (e) {
      if (seqs[path] !== seq) return;
      errors.value[path] = toCommandError(e);
      useAccessStore().noteError(path, errors.value[path]!);
      // A failed status must not leave a cached list standing as if it were current.
      if (snaps.value[path]?.fromCache) delete snaps.value[path];
    } finally {
      if (seqs[path] === seq) {
        phase.value[path] = "idle";
        delete queued[path];
      }
    }
  }

  // ---- live refresh (file watching) ----

  async function startWatch(path: string) {
    if (!useSettingsStore().autoRefresh || watched.has(path)) return;
    watched.add(path);
    if (!listening) {
      listening = true;
      try {
        await onWcStatusDelta(applyDelta);
      } catch {
        listening = false;
      }
    }
    try {
      await wcWatch(path);
    } catch {
      watched.delete(path);
    }
  }

  async function stopWatch(path: string) {
    if (!watched.delete(path)) return;
    try {
      await wcUnwatch(path);
    } catch {
      /* already gone */
    }
  }

  /** Merge a pushed change into the list. Selection and scroll position are not touched. */
  function applyDelta(d: WcStatusDelta) {
    const path = d.path;
    if (!watched.has(path)) return;
    queued[path]?.push(d);
    const prev = snaps.value[path];
    if (!prev) {
      // Not opened yet: only the sidebar numbers can follow.
      if (d.full) {
        const ws = useWorkspaceStore();
        ws.meta[path] = { ...(ws.meta[path] ?? { incoming: 0 }), ...summarize(d.upsert) };
      }
      return;
    }
    const items = mergeDelta(prev.items, d);
    const stats = { ...prev.stats };
    for (const p of d.remove) delete stats[p];
    snaps.value[path] = { ...prev, items, stats, touched: d.full ? undefined : [...d.upsert.map((s) => s.path), ...d.remove], fromCache: false };
    const ws = useWorkspaceStore();
    ws.meta[path] = { ...(ws.meta[path] ?? { incoming: 0 }), ...summarize(items) };
    // The +/- columns come from one whole-tree diff: ask again once the changes settle.
    window.clearTimeout(statsTimers[path]);
    statsTimers[path] = window.setTimeout(() => {
      if (snaps.value[path]) void loadStats(path, seqs[path] ?? 0);
    }, 800);
  }

  /** The settings switch: off stops every watcher, on watches the opened working copies again and re-checks them. */
  async function applyAutoRefresh(on: boolean) {
    if (!on) {
      await Promise.all([...watched].map((p) => stopWatch(p)));
      return;
    }
    await Promise.all(Object.keys(snaps.value).map((p) => refresh(p, { quiet: true })));
  }

  /** The working copy was removed from the list. */
  function forget(path: string) {
    void stopWatch(path);
    delete snaps.value[path];
    delete phase.value[path];
    delete errors.value[path];
    delete queued[path];
    seqs[path] = (seqs[path] ?? 0) + 1;
  }

  async function loadStats(path: string, seq: number) {
    try {
      const list = await svnDiffStats(path);
      if (seqs[path] !== seq || !snaps.value[path]) return;
      const stats: WcSnapshot["stats"] = {};
      for (const s of list) stats[s.path] = { added: s.added, removed: s.removed };
      snaps.value[path] = { ...snaps.value[path], stats };
    } catch {
      /* the +/- columns stay empty */
    }
  }

  /** Background poll: never opens a login dialog. */
  async function loadIncoming(path: string, seq: number) {
    try {
      const inc = await svnIncomingCount(path);
      if (seqs[path] !== seq || !snaps.value[path]) return;
      let author = "";
      if (inc.count > 0) {
        const prev = snaps.value[path].incoming;
        if (prev && prev.head === inc.head) author = prev.author;
        else author = (await svnIncomingLog(path).catch(() => []))[0]?.author ?? "";
      }
      if (seqs[path] !== seq || !snaps.value[path]) return;
      snaps.value[path] = {
        ...snaps.value[path],
        incoming: inc.count > 0 ? { count: inc.count, files: inc.files, head: inc.head, author, both: inc.both_changed } : null,
      };
      const ws = useWorkspaceStore();
      if (ws.meta[path]) ws.meta[path] = { ...ws.meta[path], incoming: inc.count, incomingFiles: inc.files, incomingBoth: inc.both_changed };
    } catch {
      /* offline or login needed: no banner */
    }
  }

  async function cleanup(path: string): Promise<boolean> {
    try {
      await svnCleanup(path);
      return true;
    } catch (e) {
      useToastStore().error(toCommandError(e).message);
      return false;
    }
  }

  /** `svn update` with progress; resolves with the result, or null on failure / cancel. */
  async function runUpdate(path: string, skipSnapshot = false, opts: { revision?: number | null; kind?: "upto" | "latest" | "choices"; choices?: Record<string, PreflightChoice> } = {}): Promise<UpdateResult | null> {
    if (updating.value) return null;
    updating.value = { path, filesDone: 0, target: opts.revision ?? undefined };
    const tf = useTransferStore();
    const wsd = useWorkspaceStore();
    const meta = wsd.list.find((w) => w.path === path);
    const xid = tf.begin({ op: "update", wcPath: path, wcName: meta?.name ?? t("工作副本"), branch: (meta?.branch ?? "").split("/").pop() ?? "", podId: `update:${path}`, fromRev: snap(path)?.revision ?? null, toRev: opts.revision ?? null });
    updateResult.value = null;
    updateFail.value = null;
    usePodStore().clear(`update-fail:${path}`);
    let off: (() => void) | null = null;
    try {
      off = await onSvnProgress((p) => {
        if (p.op === "update" && updating.value?.path === path) {
          updating.value = { path, filesDone: p.files_done ?? updating.value.filesDone, target: updating.value.target };
        }
      });
      const action = { action: t("更新 {name}", { name: useWorkspaceStore().list.find((w) => w.path === path)?.name ?? t("工作副本") }) };
      let result: UpdateResult;
      let raw: UpdateChoicesResult | undefined;
      if (opts.choices && opts.revision) {
        // plain objects only: a reactive proxy cannot go over the bridge
        const choices = { ...opts.choices };
        const rev = opts.revision;
        raw = await runWithAuth((c) => svnUpdateWithChoices(path, rev, choices, c, skipSnapshot), action);
        result = { revision: raw.revision, changed: raw.changed, conflicts: raw.still_conflicted, snapshot_id: raw.snapshot_id ?? null, pinned_revision: raw.pinned_revision ?? null };
      } else result = await runWithAuth((c) => svnUpdate(path, c, skipSnapshot, opts.revision), action);
      tf.finish(xid, { revision: result.revision, conflicts: result.conflicts, snapshotId: result.snapshot_id ?? null });
      updateResult.value = { path, result, closed: false, kind: opts.kind, choices: raw };
      await refresh(path);
      return result;
    } catch (e) {
      const err = toCommandError(e);
      // A stopped update keeps what came in; every other failure is told by the result below.
      if (err.kind === "cancelled") tf.stopped(xid);
      else tf.fail(xid, err.message.split("\n")[0], true);
      if (err.kind === "snapshot_failed") {
        // 更新没有执行：快照没存好。给「不存快照，仍要更新」的出口。
        const id = `update-fail:${path}`;
        usePodStore().result({
          id,
          wcPath: path,
          tone: "err",
          persistent: true,
          title: () => t("更新没有执行：快照没存好"),
          sub: err.message.split("\n")[0],
          buttons: [
            { label: () => t("不存快照，仍要更新"), kind: "secondary", run: () => { usePodStore().clear(id); void runUpdate(path, true, opts); } },
            { label: () => t("重试"), kind: "primary", run: () => { usePodStore().clear(id); void runUpdate(path, false, opts); } },
          ],
        });
        return null;
      }
      if (isSshKind(err.kind)) {
        // svn+ssh: the same reasons as in the checkout dialog.
        const id = `update-fail:${path}`;
        usePodStore().result({
          id,
          wcPath: path,
          tone: "err",
          persistent: true,
          title: () => t("更新失败：{error}", { error: sshShort(err) }),
          sub: () => t("工作副本没有变化"),
          buttons: [
            { label: () => t("看原因"), kind: "link", run: () => useAccessStore().showSsh(err, () => { usePodStore().clear(id); void runUpdate(path, skipSnapshot, opts); }) },
            { label: () => t("重试"), kind: "primary", run: () => { usePodStore().clear(id); void runUpdate(path, false, opts); } },
          ],
        });
        return null;
      }
      if (err.kind !== "cancelled" && err.kind !== "auth_required" && err.kind !== "cert_untrusted" && err.kind !== "client_cert_required" && err.kind !== "client_cert_rejected") {
        const net = NET_RE.test(err.message);
        const id = `update-fail:${path}`;
        updateFail.value = { path, message: err.message, open: false };
        usePodStore().result({
          id,
          wcPath: path,
          tone: "err",
          persistent: true,
          title: net ? () => t("更新失败：没能连接服务器") : () => t("更新失败"),
          sub: net ? () => t("工作副本没有变化") : () => t("查看原因了解详情"),
          buttons: [
            { label: () => t("查看原因"), kind: "link", run: () => { if (updateFail.value) updateFail.value.open = true; } },
            { label: () => t("重试"), kind: "primary", run: () => { usePodStore().clear(id); void runUpdate(path, false, opts); } },
          ],
        });
      }
      return null;
    } finally {
      off?.();
      updating.value = null;
    }
  }

  function closeUpdateResult() {
    if (updateResult.value) updateResult.value = { ...updateResult.value, closed: true };
  }

  const commitableCount = (path: string | null | undefined) =>
    snap(path)?.items.filter((s) => isCommitable(categoryOf(s))).length ?? 0;
  const isBusy = computed(() => updating.value !== null);

  return {
    snaps,
    phase,
    errors,
    updating,
    updateResult,
    updateFail,
    isBusy,
    snap,
    busy,
    refresh,
    applyAutoRefresh,
    forget,
    cleanup,
    runUpdate,
    closeUpdateResult,
    commitableCount,
  };
});
