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
  svnUpdate,
  toCommandError,
} from "../api/svn";
import type { CommandError, SvnStatus, UpdateResult } from "../api/types";
import { categoryOf, isCommitable } from "../utils/wc";
import { usePodStore } from "./pod";
import { useToastStore } from "./toast";
import { summarize, useWorkspaceStore } from "./workspace";

export interface WcSnapshot {
  items: SvnStatus[];
  /** +/- per file; arrives after the list (the whole-tree diff is slower than status). */
  stats: Record<string, { added: number; removed: number }>;
  /** Working copy revision (the base of the diff). */
  revision: number | null;
  incoming: { count: number; head: number; author: string } | null;
}

/** Status data per working copy, shared by the workspace and commit pages. Kept in memory only. */
export const useWcStore = defineStore("wc", () => {
  const snaps = ref<Record<string, WcSnapshot>>({});
  const phase = ref<Record<string, "idle" | "loading" | "refreshing">>({});
  const errors = ref<Record<string, CommandError | null>>({});
  const seqs: Record<string, number> = {};

  // ---- update (svn update) ----
  const updating = ref<{ path: string; filesDone: number } | null>(null);
  /** The banner after an update: shown on the workspace page. */
  const updateResult = ref<{ path: string; result: UpdateResult; closed: boolean } | null>(null);

  /** 更新失败的原因：状态舱「查看原因」打开工作区里的对话框。 */
  const updateFail = ref<{ path: string; message: string; open: boolean } | null>(null);
  const NET_RE = /E170013|E731001|E670002|E670003|E670008|Unable to connect|No such host|timed out|nodename nor servname/i;

  const snap = (path: string | null | undefined) => (path ? snaps.value[path] ?? null : null);
  const busy = (path: string | null | undefined) => (path ? phase.value[path] ?? "idle" : "idle");

  async function refresh(path: string, opts: { quiet?: boolean } = {}): Promise<void> {
    const seq = (seqs[path] = (seqs[path] ?? 0) + 1);
    const hadSnap = !!snaps.value[path];
    if (!(opts.quiet && hadSnap)) phase.value[path] = hadSnap ? "refreshing" : "loading";
    try {
      const [items, info] = await Promise.all([
        svnStatus(path),
        svnInfo(path).catch(() => null),
      ]);
      if (seqs[path] !== seq) return;
      const prev = snaps.value[path];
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
    } finally {
      if (seqs[path] === seq) phase.value[path] = "idle";
    }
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
        incoming: inc.count > 0 ? { count: inc.count, head: inc.head, author } : null,
      };
      const ws = useWorkspaceStore();
      if (ws.meta[path]) ws.meta[path] = { ...ws.meta[path], incoming: inc.count };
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
  async function runUpdate(path: string, skipSnapshot = false): Promise<UpdateResult | null> {
    if (updating.value) return null;
    updating.value = { path, filesDone: 0 };
    updateResult.value = null;
    updateFail.value = null;
    usePodStore().clear(`update-fail:${path}`);
    let off: (() => void) | null = null;
    try {
      off = await onSvnProgress((p) => {
        if (p.op === "update" && updating.value?.path === path) {
          updating.value = { path, filesDone: p.files_done ?? updating.value.filesDone };
        }
      });
      const result = await runWithAuth((c) => svnUpdate(path, c, skipSnapshot));
      updateResult.value = { path, result, closed: false };
      await refresh(path);
      return result;
    } catch (e) {
      const err = toCommandError(e);
      if (err.kind === "snapshot_failed") {
        // 更新没有执行：快照没存好。给「不存快照，仍要更新」的出口。
        const id = `update-fail:${path}`;
        usePodStore().result({
          id,
          wcPath: path,
          tone: "err",
          persistent: true,
          title: "更新没有执行：快照没存好",
          sub: err.message.split("\n")[0],
          buttons: [
            { label: "不存快照，仍要更新", kind: "secondary", run: () => { usePodStore().clear(id); void runUpdate(path, true); } },
            { label: "重试", kind: "primary", run: () => { usePodStore().clear(id); void runUpdate(path); } },
          ],
        });
        return null;
      }
      if (err.kind !== "cancelled" && err.kind !== "auth_required" && err.kind !== "cert_untrusted") {
        const net = NET_RE.test(err.message);
        const id = `update-fail:${path}`;
        updateFail.value = { path, message: err.message, open: false };
        usePodStore().result({
          id,
          wcPath: path,
          tone: "err",
          persistent: true,
          title: net ? "更新失败：没能连接服务器" : "更新失败",
          sub: net ? "工作副本没有变化" : "查看原因了解详情",
          buttons: [
            { label: "查看原因", kind: "link", run: () => { if (updateFail.value) updateFail.value.open = true; } },
            { label: "重试", kind: "primary", run: () => { usePodStore().clear(id); void runUpdate(path); } },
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
    cleanup,
    runUpdate,
    closeUpdateResult,
    commitableCount,
  };
});
