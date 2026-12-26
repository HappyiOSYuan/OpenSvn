import { defineStore } from "pinia";
import { computed, reactive, ref, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { onSvnProgress, svnCancel, svnRevertCommits, svnRevertCommitsPrecheck, svnRevertCommitsPreview, toCommandError } from "../api/svn";
import type { RevertPreview, RevertPrecheck } from "../api/types";
import { usePodStore } from "./pod";
import { useStashStore } from "./stash";
import { useBranchStore, goto } from "./branch";
import { useMergeStore, type MergeRecord } from "./merge";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { t } from "../i18n";
import { listText } from "../i18n";

const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));
const reduced = () => document.documentElement.classList.contains("rm");

/** 撤销这次提交（after-commit handoff 2）：确认面板、预览、执行；结果沿用合并的结果条、退回操作前和被拒说明。 */
export const useRevertStore = defineStore("revert", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();
  const br = useBranchStore();
  const mg = useMergeStore();
  const st = useStashStore();

  const running = ref(false);
  const panel = reactive({
    open: false,
    hidden: false,
    leaving: false,
    step: "form" as "form" | "preview",
    revs: [] as number[],
    pre: null as RevertPrecheck | null,
    prePhase: "idle" as "idle" | "loading" | "ready" | "error",
    preError: "",
    preview: null as RevertPreview | null,
    pvPhase: "idle" as "idle" | "loading" | "ready" | "error",
    pvError: "",
    updating: false,
  });
  let preSeq = 0;
  const path = computed(() => ws.currentPath ?? "");
  const sorted = computed(() => [...panel.revs].sort((a, b) => b - a));
  const label = computed(() => (panel.revs.length === 1 ? `r${panel.revs[0]}` : t("{n} 个提交", { n: panel.revs.length })));
  const revText = computed(() => listText(sorted.value.map((r) => `r${r}`)));
  const command = computed(() => `svn merge -c ${sorted.value.map((r) => `-${r}`).join(",")} ^/${br.cur.full} .`);
  /** What stands in the way: local changes (conflicts first), mixed revisions. */
  const block = computed(() => {
    const p = panel.pre;
    if (!p) return null;
    if (p.local_changes > 0 || p.conflicts > 0) return { kind: "local" as const, n: p.local_changes, conflicts: p.conflicts };
    if (p.mixed_revisions) return { kind: "mixed" as const, min: p.min_rev, max: p.max_rev };
    if (p.blocked_kind === "not_in_working_copy" || p.blocked_kind === "refused") return { kind: "other" as const, reason: p.blocked_reason ?? t("这些提交现在不能撤销") };
    return null;
  });
  const canRun = computed(() => panel.prePhase === "ready" && !block.value && !running.value && !!panel.pre?.can_revert);

  async function open(revs: number[]) {
    if (!path.value || panel.open || running.value || !revs.length) return;
    Object.assign(panel, { open: true, hidden: false, leaving: false, step: "form", revs: [...revs], pre: null, prePhase: "idle", preError: "", preview: null, pvPhase: "idle", pvError: "", updating: false });
    void loadPrecheck();
  }
  function close() {
    if (running.value) return;
    panel.open = false;
    panel.step = "form";
  }
  async function loadPrecheck() {
    const p = path.value;
    if (!p) return;
    const my = ++preSeq;
    panel.prePhase = "loading";
    try {
      const r = await runWithAuth((c) => svnRevertCommitsPrecheck(p, [...panel.revs], c));
      if (my !== preSeq) return;
      panel.pre = r;
      panel.prePhase = "ready";
    } catch (e) {
      if (my !== preSeq) return;
      panel.preError = toCommandError(e).message;
      panel.prePhase = "error";
    }
  }
  async function openPreview() {
    const p = path.value;
    if (!canRun.value || !p) return;
    panel.step = "preview";
    panel.pvPhase = "loading";
    panel.pvError = "";
    panel.preview = null;
    try {
      panel.preview = await runWithAuth((c) => svnRevertCommitsPreview(p, [...panel.revs], c));
      panel.pvPhase = "ready";
    } catch (e) {
      panel.pvPhase = "error";
      panel.pvError = toCommandError(e).message;
    }
  }

  // ---- 前置检查里的出口（同合并） ----
  async function updateFirst() {
    if (panel.updating) return;
    panel.updating = true;
    panel.hidden = true;
    try {
      await wc.runUpdate(path.value);
    } finally {
      panel.updating = false;
      panel.hidden = false;
      void loadPrecheck();
    }
  }
  function stashFirst() {
    panel.hidden = true;
    st.openDialog();
    const stop = watch(
      () => st.dialog.open,
      async (o) => {
        if (o) return;
        stop();
        panel.hidden = false;
        await sleep(300);
        void loadPrecheck();
      },
    );
  }
  function goResolve() {
    close();
    goto("/conflict");
  }
  function goCommit() {
    close();
    goto("/commit");
  }

  // ---- 执行 ----
  async function run() {
    const p = path.value;
    if (!canRun.value || !p) return;
    const revs = [...sorted.value];
    const infos = panel.pre?.revisions ?? [];
    const first = infos.find((i) => i.revision === revs[0]);
    const cmd = command.value;
    const base = br.cur;
    const baseRev = br.curRev;
    running.value = true;
    panel.leaving = true;
    await sleep(reduced() ? 120 : 220);
    panel.open = false;
    panel.leaving = false;
    panel.step = "form";
    const id = `revert:${p}`;
    const total = revs.length;
    const title = total === 1 ? () => t("正在撤销 r{rev}", { rev: revs[0] }) : () => t("正在撤销 {revs}", { revs: listText(revs.map((r) => `r${r}`)) });
    pod.task({ id, wcPath: p, title, sub: () => t("时光机正在存一份"), sideText: total === 1 ? () => t("正在撤销 r{rev}…", { rev: revs[0] }) : () => t("正在撤销 {n} 个提交…", { n: total }), progress: null, buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("revert_commits").catch(() => undefined) }] });
    let off: (() => void) | null = null;
    let seen = 0;
    try {
      off = await onSvnProgress((e) => {
        if (e.op !== "revert_commits") return;
        const m = /reverse-merging r(\d+)|Reverse-merging r(\d+)/i.exec(e.line);
        if (m) {
          seen++;
          const n = Number(m[1] ?? m[2]);
          pod.progress(id, total > 1 ? Math.min(95, Math.round((seen / total) * 90)) : null, total > 1 ? () => t("r{n}，第 {seen} / {total} 个", { n, seen: Math.min(seen, total), total }) : `r${n}`);
        }
      });
      const r = await runWithAuth((c) => svnRevertCommits(p, revs, c));
      off?.();
      off = null;
      pod.clear(id);
      const rec: MergeRecord = {
        kind: "revert",
        path: p,
        sourceUrl: "",
        sourceName: (first?.summary ?? "").trim(),
        revs,
        count: revs.length,
        snapshotId: r.snapshot_id,
        conflicts: r.conflicts,
        mergeinfo: r.mergeinfo_changed,
        message: r.suggested_message,
        incomplete: false,
        baseName: base.full,
        baseRev,
        repoRoot: br.layout?.repo_root ?? "",
        command: cmd,
        at: Date.now(),
      };
      await wc.refresh(p);
      mg.setRecord(rec);
      useWsViewStore().stamp++;
      const n = r.conflicts.length;
      const rt = () => listText(revs.map((x) => `r${x}`));
      const back = { label: () => t("退回操作前"), kind: "secondary" as const, run: () => mg.askUndo(rec.snapshotId) };
      if (n) {
        pod.result({ id: `revert-done:${p}`, wcPath: p, tone: "warn", persistent: true, title: () => t("已撤销 {rt}，{n} 个文件有冲突", { rt: rt(), n }), sub: () => t("{file} 要先解决才能提交", { file: r.conflicts[0].split("/").pop() ?? "" }), buttons: [{ label: () => t("去解决"), kind: "primary", run: () => goto("/conflict") }] });
        const view = useWsViewStore();
        view.selected = [r.conflicts[0]];
        view.focus = r.conflicts[0];
        view.anchor = r.conflicts[0];
        goto("/workspace");
      } else {
        pod.result({ id: `revert-done:${p}`, wcPath: p, tone: "ok", ttl: 6000, title: () => t("已撤销 {rt} 的改动", { rt: rt() }), sub: () => t("结果在工作副本里，还没提交"), buttons: [back] });
        goto("/commit");
      }
    } catch (e) {
      off?.();
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
      if (err.kind === "not_clean" || err.kind === "mixed_revisions" || err.kind === "not_in_working_copy") {
        panel.open = true;
        void loadPrecheck();
        return;
      }
      if (err.kind === "cancelled") {
        await wc.refresh(p);
        pod.result({ id: `revert-fail:${p}`, wcPath: p, tone: "warn", persistent: true, title: () => t("已取消撤销"), sub: () => t("工作副本里可能留下了撤销的一部分"), buttons: err.snapshot_id ? [{ label: () => t("退回操作前"), kind: "primary", run: () => mg.askUndo(err.snapshot_id ?? null, { baseName: base.full, baseRev }) }] : [] });
        return;
      }
      pod.result({ id: `revert-fail:${p}`, wcPath: p, tone: "err", persistent: true, title: () => t("撤销失败"), sub: () => t("工作副本没有变化"), buttons: [{ label: () => t("查看原因"), kind: "link", run: () => br.showFail(t("撤销失败"), err.message) }] });
    } finally {
      running.value = false;
      pod.clear(id);
    }
  }

  return { running, panel, sorted, label, revText, command, block, canRun, open, close, loadPrecheck, openPreview, updateFirst, stashFirst, goResolve, goCommit, run };
});
