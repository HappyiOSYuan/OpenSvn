import { defineStore } from "pinia";
import { computed, nextTick, reactive, ref } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { svnCompare, svnCompareFile, svnRestoreOptions, svnRestoreToRevision, svnRestoreUndo, svnCancel, toCommandError } from "../api/svn";
import type { CompareFile, DiffFile, RestoreMode, RestoreOptions } from "../api/types";
import { goto, useBranchStore } from "./branch";
import { usePodStore } from "./pod";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { t } from "../i18n";
import { clauses } from "../i18n";

const baseName = (p: string) => p.slice(p.lastIndexOf("/") + 1) || p;

/** 把文件或目录恢复到某个版本（after-commit handoff 3）：确认框、改名两种模式、删除后加回、目录整体恢复。 */
export const useRestoreStore = defineStore("restore", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();
  const tm = useTmStore();
  const br = useBranchStore();

  const dlg = reactive({
    open: false,
    busy: false,
    target: "",
    revision: 0,
    /** 「r3288 高远，12月14日 10:40」 */
    who: "",
    phase: "loading" as "loading" | "ready" | "error",
    error: "",
    opts: null as RestoreOptions | null,
    mode: "current" as RestoreMode,
    diff: null as DiffFile | null,
    diffPhase: "idle" as "idle" | "loading" | "ready" | "error",
    /** 目录整体恢复：会改动的文件（rN 和现在比，新增的要删、删掉的要加回）。 */
    dirFiles: [] as CompareFile[],
  });
  const path = computed(() => ws.currentPath ?? "");
  /** 恢复完、还没提交的文件：提交页在文件树上方写一条「X 恢复成了 rN 的样子」。 */
  const notes = ref<Record<string, { file: string; rev: number; added: boolean }[]>>({});
  const notesOf = (p: string) => notes.value[p] ?? [];
  const clearNotes = (p: string) => {
    const { [p]: _gone, ...rest } = notes.value;
    notes.value = rest;
  };
  const name = computed(() => baseName(dlg.target));
  const isDir = computed(() => dlg.opts?.node_kind === "dir");
  const kind = computed(() => dlg.opts?.kind ?? "normal");
  const renamed = computed(() => kind.value === "renamed");
  const deleted = computed(() => kind.value === "deleted");
  const absent = computed(() => kind.value === "absent");
  const local = computed(() => !!dlg.opts?.has_local_changes && dlg.opts.exists_now);
  const localStat = computed(() => (path.value ? wc.snap(path.value)?.stats[dlg.target] ?? null : null));
  const wcRev = computed(() => dlg.opts?.base_revision ?? wc.snap(path.value)?.revision ?? null);
  const repoPath = (p: string) => `^/${br.cur.full}/${p}`;
  const command = computed(() => {
    const o = dlg.opts;
    if (!o) return "";
    const r = dlg.revision;
    if (isDir.value) return `svn merge -r ${wcRev.value ?? "BASE"}:${r} ${repoPath(dlg.target)}@${wcRev.value ?? "BASE"} ${dlg.target}`;
    if (deleted.value || (renamed.value && dlg.mode === "original")) return `svn copy ${repoPath(dlg.target)}@${r} ${dlg.target}`;
    const into = renamed.value ? o.current_path ?? dlg.target : dlg.target;
    return `svn export --force ${repoPath(dlg.target)}@${r} ${into}`;
  });
  /** 「和现在相比」：恢复后会加回 / 删掉的行数（比较结果是 rN → 现在，所以正负号对调）。 */
  const stat = computed(() => (dlg.diff && !dlg.diff.binary && dlg.diff.too_large == null ? { added: dlg.diff.removed, removed: dlg.diff.added } : null));
  /** 预览：第一块里最多 5 行，正负号按「恢复后会怎样」画。 */
  const preview = computed(() => {
    const d = dlg.diff;
    const h = d?.hunks[0];
    if (!h) return [];
    const flip = h.lines.filter((l) => l.kind === "add" || l.kind === "del").map((l) => ({ kind: l.kind === "add" ? "del" : "add", text: l.text }));
    return flip.slice(0, 5);
  });
  const showPreview = computed(() => !isDir.value && !deleted.value && !absent.value && !(renamed.value && dlg.mode === "original") && dlg.diffPhase !== "idle");
  const unavailable = computed(() => {
    const o = dlg.opts;
    if (!o) return "";
    if (absent.value) return isDir.value ? t("这个目录在 r{rev} 时还没有，不能恢复成那个样子", { rev: dlg.revision }) : t("这个文件在 r{rev} 时还没有，不能恢复成那个样子", { rev: dlg.revision });
    if (deleted.value && o.exists_now) return t("原位置已经有一个 {value}，先改名或移走它", { value: name.value });
    return "";
  });

  async function open(target: string, revision: number, who = "") {
    if (!path.value) return;
    Object.assign(dlg, { open: true, busy: false, target, revision, who, phase: "loading", error: "", opts: null, mode: "current", diff: null, diffPhase: "idle", dirFiles: [] });
    try {
      const o = await runWithAuth((c) => svnRestoreOptions(path.value, target, revision, c));
      if (!dlg.open || dlg.target !== target) return;
      dlg.opts = o;
      dlg.phase = "ready";
      if (o.kind === "normal" && o.node_kind === "dir") void loadDir();
      else if (o.kind === "normal" || o.kind === "renamed") void loadDiff(o.kind === "renamed" ? o.current_path ?? target : target);
    } catch (e) {
      dlg.phase = "error";
      dlg.error = toCommandError(e).message;
    }
  }
  async function loadDir() {
    dlg.diffPhase = "loading";
    try {
      const r = await runWithAuth((c) => svnCompare(path.value, dlg.revision, "WORKING", dlg.target, c));
      if (dlg.open) {
        dlg.dirFiles = r.files.filter((f) => f.kind === "file");
        dlg.diffPhase = "ready";
      }
    } catch {
      dlg.diffPhase = "error";
    }
  }
  async function loadDiff(file: string) {
    if (dlg.opts?.node_kind === "dir") return;
    dlg.diffPhase = "loading";
    try {
      const d = await runWithAuth((c) => svnCompareFile(path.value, file, dlg.revision, "WORKING", c));
      if (dlg.open) {
        dlg.diff = d;
        dlg.diffPhase = "ready";
      }
    } catch {
      dlg.diffPhase = "error";
    }
  }
  function close() {
    if (!dlg.busy) dlg.open = false;
  }

  async function run() {
    const p = path.value;
    const o = dlg.opts;
    if (!p || !o || dlg.busy || unavailable.value) return;
    dlg.busy = true;
    const target = dlg.target;
    const rev = dlg.revision;
    const file = name.value;
    const id = `restore-rev:${p}`;
    pod.task({ id, wcPath: p, title: () => t("正在恢复 {file}", { file }), sub: () => t("时光机正在存一份"), sideText: () => t("正在恢复 {file}…", { file }), progress: null, buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("restore_rev").catch(() => undefined) }] });
    try {
      const r = await runWithAuth((c) => svnRestoreToRevision(p, target, rev, renamed.value ? dlg.mode : undefined, c));
      pod.clear(id);
      dlg.open = false;
      dlg.busy = false;
      await wc.refresh(p);
      useWsViewStore().stamp++;
      void tm.reload({ quiet: true });
      const dir = r.node_kind === "dir";
      notes.value = { ...notes.value, [p]: [...notesOf(p).filter((n) => n.file !== (r.path || target)), { file: r.path || target, rev, added: r.action === "copy" }] };
      const shownPath = r.path || target;
      const view = useWsViewStore();
      view.selected = [shownPath];
      view.focus = shownPath;
      view.anchor = shownPath;
      if (!dir) tm.mark([{ path: shownPath, label: t("已恢复") }]);
      // 路由切换会结束撤销浮条：先切过去，再放浮条
      const { default: router } = await import("../router");
      await router.push("/workspace");
      await nextTick();
      await new Promise<void>((res) => window.setTimeout(res, 60));
      const conflicts = r.conflicts.length;
      const snapId = r.snapshot_id;
      const done = deleted.value || r.action === "copy" ? () => t("已恢复 {file}", { file }) : () => t("已把 {file} 恢复成 r{rev} 的样子", { file, rev });
      if (conflicts) {
        pod.result({ wcPath: p, tone: "warn", persistent: true, title: () => clauses([done(), t("{n} 个文件有冲突", { n: conflicts })]), sub: () => t("解决冲突后才能提交"), buttons: [{ label: () => t("去解决"), kind: "primary", run: () => goto("/conflict") }] });
        return;
      }
      if (snapId) {
        pod.undo({ wcPath: p, title: done, sub: () => t("是本地改动，还没提交"), label: () => t("撤销"), viewLabel: () => t("在时光机里看"), onUndo: () => void undo(p, snapId), onView: () => void tm.openDrawer({ snapId }) });
      } else pod.result({ wcPath: p, tone: "ok", ttl: 6000, title: done, sub: () => t("是本地改动，还没提交") });
    } catch (e) {
      pod.clear(id);
      dlg.busy = false;
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted" || err.kind === "cancelled") return;
      if (err.kind === "not_clean" || err.kind === "mixed_revisions") {
        dlg.error = err.message;
        void open(target, rev, dlg.who);
        return;
      }
      dlg.open = false;
      pod.result({ wcPath: p, tone: "err", persistent: true, title: () => t("没能恢复 {file}", { file }), sub: () => t("工作副本没有变化"), buttons: [{ label: () => t("查看原因"), kind: "link", run: () => br.showFail(t("恢复失败"), err.message) }] });
    }
  }

  /** 撤销 = 把时光机里恢复前的那份写回；加回来的文件 svn revert 掉。 */
  async function undo(p: string, snapId: string) {
    try {
      const r = await svnRestoreUndo(p, snapId);
      await wc.refresh(p);
      useWsViewStore().stamp++;
      void tm.reload({ quiet: true });
      const bad = r.failed.length;
      pod.result({ wcPath: p, tone: bad ? "warn" : "ok", persistent: bad > 0, ttl: 3000, title: bad ? () => t("退回到恢复之前没有完全完成，{bad} 个文件没有处理", { bad }) : () => t("已退回到恢复之前"), sub: bad ? r.failed[0] : undefined });
    } catch (e) {
      pod.result({ wcPath: p, tone: "err", persistent: true, title: () => t("没能退回到恢复之前"), sub: toCommandError(e).message.split("\n")[0] });
    }
  }

  return { notes, notesOf, clearNotes, dlg, name, isDir, kind, renamed, deleted, absent, local, localStat, wcRev, command, stat, preview, showPreview, unavailable, open, close, run };
});
