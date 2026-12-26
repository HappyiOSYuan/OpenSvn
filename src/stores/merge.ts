import { defineStore } from "pinia";
import { computed, reactive, ref, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { mergeEligible, mergePrecheck, mergePreview, mergeUndo, onSvnProgress, svnAuthList, svnCancel, svnMerge, toCommandError } from "../api/svn";
import type { HookFault, CommandError, MergePrecheck, MergePreview, SvnLogEntry } from "../api/types";
import { copyText } from "../utils/clipboard";
import { refOf } from "../utils/branch";
import { usePodStore } from "./pod";
import { useStashStore } from "./stash";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { goto, useBranchStore } from "./branch";
import { faultText, reasonText } from "../utils/hookReject";
import { t } from "../i18n";
import { listText } from "../i18n";

const KEY = "opensvn.merges";
const NET_RE = /E170013|E731001|E670002|E670003|E670008|Unable to connect|No such host|timed out|nodename nor servname/i;
const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));
const reduced = () => document.documentElement.classList.contains("rm");

/** A merge that is in the working copy and not committed yet. */
export interface MergeRecord {
  /** "revert": the result of 撤销这次提交 (the same bar, undo and rejection dialogs, other words). Missing = a merge. */
  kind?: "merge" | "revert";
  path: string;
  sourceUrl: string;
  sourceName: string;
  revs: number[];
  count: number;
  snapshotId: string | null;
  conflicts: string[];
  mergeinfo: boolean;
  message: string;
  incomplete: boolean;
  baseName: string;
  baseRev: number | null;
  repoRoot: string;
  command: string;
  at: number;
}

/** A commit the server refused (authz or a pre-commit hook). */
export interface Rejection {
  kind: "authz" | "hook";
  message: string;
  hook: string;
  /** The hook svn named; null when it did not. */
  hookName: string | null;
  /** The hook script itself is broken. */
  fault: HookFault | null;
  /** "/trunk" */
  target: string;
  user: string;
}

function loadRecords(): Record<string, MergeRecord> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, MergeRecord>;
  } catch {
    return {};
  }
}
const revText = (revs: number[]) => listText(revs.map((r) => `r${r}`));

/** 合并（branches handoff 2.6 - 2.9）：合并面板、结果条、撤销、提交被拒。 */
export const useMergeStore = defineStore("merge", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();
  const tm = useTmStore();
  const st = useStashStore();
  const br = useBranchStore();

  const records = ref<Record<string, MergeRecord>>(loadRecords());
  const persist = () => localStorage.setItem(KEY, JSON.stringify(records.value));
  const recordOf = (p: string | null | undefined) => (p ? records.value[p] ?? null : null);
  const current = computed(() => recordOf(ws.currentPath));
  function setRecord(r: MergeRecord) {
    records.value = { ...records.value, [r.path]: r };
    persist();
  }
  function dropRecord(p: string) {
    const { [p]: _gone, ...rest } = records.value;
    records.value = rest;
    persist();
  }
  // A merge that is no longer in the working copy (reverted by hand, committed elsewhere): the bar goes away.
  const gone = computed(() =>
    Object.keys(records.value).filter((p) => {
      const s = wc.snaps[p];
      return !!s && !s.fromCache && !s.items.some((x) => (x.status_code || x.status) !== "unversioned");
    }),
  );
  watch(gone, (list) => {
    if (running.value) return;
    for (const p of list) dropRecord(p);
  });

  // ---- the merge panel ----
  const running = ref(false);
  const panel = reactive({
    open: false,
    hidden: false,
    leaving: false,
    step: "form" as "form" | "preview",
    srcUrl: "",
    srcMenu: false,
    browse: false,
    mode: "pick" as "all" | "pick",
    picked: [] as number[],
    eligible: [] as SvnLogEntry[],
    elPhase: "idle" as "idle" | "loading" | "ready" | "error",
    elError: "",
    pre: null as MergePrecheck | null,
    prePhase: "idle" as "idle" | "loading" | "ready" | "error",
    preview: null as MergePreview | null,
    pvPhase: "idle" as "idle" | "loading" | "ready" | "error",
    pvError: "",
    updating: false,
  });
  let elSeq = 0;
  let preSeq = 0;

  const path = computed(() => ws.currentPath ?? "");
  const src = computed(() => refOf(panel.srcUrl));
  const srcItem = computed(() => br.itemOf(panel.srcUrl));
  const target = computed(() => br.cur);
  const revsArg = computed(() => (panel.mode === "pick" ? [...panel.picked].sort((a, b) => a - b) : []));
  const count = computed(() => (panel.mode === "pick" ? panel.picked.length : panel.eligible.length));
  const relUrl = (url: string) => {
    const root = br.layout?.repo_root;
    return root && url.startsWith(root) ? `^${url.slice(root.length)}` : url;
  };
  const command = computed(() => (panel.mode === "pick" && revsArg.value.length ? `svn merge -c ${revsArg.value.join(",")} ${relUrl(panel.srcUrl)}` : `svn merge ${relUrl(panel.srcUrl)}`));
  /** What blocks the merge: conflicts, local changes, mixed revisions. */
  const block = computed(() => {
    const p = panel.pre;
    if (!p) return null;
    if (p.conflicts > 0 || p.local_changes > 0) return { kind: "local" as const, n: p.local_changes, conflicts: p.conflicts };
    if (p.mixed_revisions) return { kind: "mixed" as const, min: p.min_rev, max: p.max_rev };
    return null;
  });
  const canMerge = computed(
    () => panel.prePhase === "ready" && !block.value && panel.elPhase === "ready" && count.value > 0 && !running.value && !!panel.srcUrl,
  );
  /** Revisions the message and the bar name: the picked ones, or everything eligible. */
  const mergedRevs = computed(() => (panel.mode === "pick" ? revsArg.value : panel.eligible.map((r) => r.revision)));

  /** The branch that was touched last (for merging back into trunk), or trunk (for a sync). */
  function defaultSource(): string {
    const items = br.repo?.items ?? [];
    if (br.cur.kind === "trunk") {
      const b = items.filter((x) => x.kind === "branch").sort((a, c) => (a.date < c.date ? 1 : -1))[0];
      return b?.url ?? "";
    }
    return items.find((x) => x.kind === "trunk")?.url ?? (br.projectRoot ? `${br.projectRoot}/trunk` : "");
  }

  let opening = false;
  async function openPanel(o: { srcUrl?: string; picked?: number[] } = {}) {
    if (!path.value || panel.open || running.value || opening) return;
    // 菜单先关再开面板（弹出框离场 140ms），两层不叠在一起。
    if (br.menu.open) {
      opening = true;
      br.closeMenu();
      await sleep(reduced() ? 0 : 160);
      opening = false;
      if (panel.open || running.value) return;
    }
    br.resetBrowse();
    Object.assign(panel, {
      open: true,
      hidden: false,
      leaving: false,
      step: "form",
      srcMenu: false,
      browse: false,
      mode: "pick",
      picked: [...(o.picked ?? [])],
      eligible: [],
      elPhase: "idle",
      elError: "",
      pre: null,
      prePhase: "idle",
      preview: null,
      pvPhase: "idle",
      pvError: "",
      srcUrl: o.srcUrl ?? "",
    });
    void loadPrecheck();
    if (!panel.srcUrl) {
      if (br.phase !== "ready") await br.loadRepo();
      panel.srcUrl = defaultSource();
    }
    void loadEligible(o.picked);
  }
  function closePanel() {
    if (running.value) return;
    panel.open = false;
    panel.srcMenu = false;
    panel.browse = false;
    panel.step = "form";
  }
  async function loadPrecheck() {
    const p = path.value;
    if (!p) return;
    const my = ++preSeq;
    panel.prePhase = "loading";
    try {
      const r = await mergePrecheck(p);
      if (my !== preSeq) return;
      panel.pre = r;
      panel.prePhase = "ready";
    } catch {
      if (my !== preSeq) return;
      panel.prePhase = "error";
    }
  }
  async function loadEligible(keep?: number[]) {
    const p = path.value;
    if (!p || !panel.srcUrl) {
      panel.elPhase = "ready";
      return;
    }
    const my = ++elSeq;
    panel.elPhase = "loading";
    panel.elError = "";
    panel.eligible = [];
    try {
      const list = await runWithAuth((c) => mergeEligible(p, panel.srcUrl, c));
      if (my !== elSeq) return;
      panel.eligible = list;
      panel.elPhase = "ready";
      const have = new Set(list.map((r) => r.revision));
      panel.picked = (keep ?? panel.picked).filter((r) => have.has(r));
      if (panel.mode === "pick" && !panel.picked.length && list.length) panel.picked = [list[list.length - 1].revision];
    } catch (e) {
      if (my !== elSeq) return;
      panel.elPhase = "error";
      panel.elError = toCommandError(e).message;
    }
  }
  function setSource(url: string) {
    panel.srcUrl = url;
    panel.srcMenu = false;
    panel.browse = false;
    panel.picked = [];
    panel.preview = null;
    void loadEligible();
  }
  function setMode(m: "all" | "pick") {
    if (panel.mode === m) return;
    panel.mode = m;
    panel.preview = null;
    if (m === "pick" && !panel.picked.length && panel.eligible.length) panel.picked = [panel.eligible[panel.eligible.length - 1].revision];
  }
  function togglePick(rev: number) {
    panel.picked = panel.picked.includes(rev) ? panel.picked.filter((r) => r !== rev) : [...panel.picked, rev];
    panel.preview = null;
  }

  async function openPreview() {
    const p = path.value;
    if (!canMerge.value || !p) return;
    panel.step = "preview";
    panel.pvPhase = "loading";
    panel.pvError = "";
    panel.preview = null;
    try {
      panel.preview = await runWithAuth((c) => mergePreview(p, panel.srcUrl, [...revsArg.value], c));
      panel.pvPhase = "ready";
    } catch (e) {
      panel.pvPhase = "error";
      panel.pvError = toCommandError(e).message;
    }
  }

  // ---- precheck helpers ----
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
      async (open) => {
        if (open) return;
        stop();
        panel.hidden = false;
        await sleep(300);
        void loadPrecheck();
      },
    );
  }
  function goResolve() {
    closePanel();
    goto("/conflict");
  }
  function goCommit() {
    closePanel();
    goto("/commit");
  }

  // ---- run ----
  async function runMerge() {
    const p = path.value;
    if (!canMerge.value || !p) return;
    const url = panel.srcUrl;
    const s = refOf(url);
    const revs = [...revsArg.value];
    const all = mergedRevs.value;
    const total = all.length;
    const cmd = command.value;
    const base = br.cur;
    const baseRev = br.curRev;
    const eligibleMsg = panel.eligible.map((r) => r.revision);
    running.value = true;
    panel.leaving = true;
    await sleep(reduced() ? 120 : 220);
    panel.open = false;
    panel.leaving = false;
    panel.step = "form";
    const id = `merge:${p}`;
    pod.task({
      id,
      wcPath: p,
      title: () => t("正在合并 {full}", { full: s.full }),
      sub: () => t("正在存快照"),
      sideText: () => t("正在合并 {name}…", { name: s.name }),
      progress: null,
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("merge").catch(() => undefined) }],
    });
    let off: (() => void) | null = null;
    let seen = 0;
    try {
      off = await onSvnProgress((e) => {
        if (e.op !== "merge") return;
        const m = /Merging r(\d+)/.exec(e.line);
        if (m) {
          seen++;
          pod.progress(id, total ? Math.min(95, Math.round((seen / total) * 90)) : null, () => t("r{rev}，第 {seen} / {total} 个版本", { rev: m[1], seen: Math.min(seen, total), total }));
        } else if (seen === 0) pod.progress(id, null, () => t("正在合并"));
      });
      const r = await runWithAuth((c) => svnMerge(p, url, revs, c));
      off?.();
      off = null;
      pod.clear(id);
      const list = revs.length ? revs : eligibleMsg;
      const rec: MergeRecord = {
        path: p,
        sourceUrl: url,
        sourceName: s.full,
        revs: list,
        count: list.length,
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
      setRecord(rec);
      await br.loadLayout();
      await wc.refresh(p);
      useWsViewStore().stamp++;
      const n = r.conflicts.length;
      const undoBtn = { label: () => t("撤销合并"), kind: "secondary" as const, run: () => askUndo(rec.snapshotId) };
      if (n) {
        pod.result({
          id: `merge-done:${p}`,
          wcPath: p,
          tone: "warn",
          persistent: true,
          title: () => t("已合并 {count} 个版本，{n} 个文件有冲突", { count: rec.count, n }),
          sub: () => t("{file} 要先解决才能提交", { file: r.conflicts[0].split("/").pop() ?? "" }),
          buttons: [undoBtn, { label: () => t("去解决"), kind: "primary", run: () => goto("/conflict") }],
        });
      } else {
        pod.result({
          id: `merge-done:${p}`,
          wcPath: p,
          tone: "ok",
          ttl: 6000,
          title: () => t("已合并 {count} 个版本", { count: rec.count }),
          sub: () => t("结果在工作副本里，还没提交"),
          buttons: [undoBtn, { label: () => t("去提交"), kind: "primary", run: () => goto("/commit") }],
        });
      }
    } catch (e) {
      off?.();
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
      if (err.kind === "not_clean" || err.kind === "mixed_revisions") {
        panel.open = true;
        void loadPrecheck();
        return;
      }
      if (err.snapshot_id || err.kind === "cancelled") {
        const rec: MergeRecord = {
          path: p,
          sourceUrl: url,
          sourceName: s.full,
          revs: revs.length ? revs : eligibleMsg,
          count: (revs.length ? revs : eligibleMsg).length,
          snapshotId: err.snapshot_id ?? null,
          conflicts: [],
          mergeinfo: false,
          message: "",
          incomplete: true,
          baseName: base.full,
          baseRev,
          repoRoot: br.layout?.repo_root ?? "",
          command: cmd,
          at: Date.now(),
        };
        setRecord(rec);
        await wc.refresh(p);
        const net = NET_RE.test(err.message);
        pod.result({
          id: `merge-fail:${p}`,
          wcPath: p,
          tone: "err",
          persistent: true,
          title: err.kind === "cancelled" ? () => t("已取消合并，没有做完") : net ? () => t("合并中断了：没能连接服务器") : () => t("合并中断了"),
          sub: () => t("工作副本里留下了已合并的部分"),
          buttons: [
            { label: () => t("查看原因"), kind: "link", run: () => br.showFail(t("合并中断了"), err.message) },
            { label: () => t("撤销合并"), kind: "primary", run: () => askUndo(rec.snapshotId) },
          ],
        });
        return;
      }
      pod.result({
        id: `merge-fail:${p}`,
        wcPath: p,
        tone: "err",
        persistent: true,
        title: () => t("合并失败"),
        sub: () => t("工作副本没有变化"),
        buttons: [{ label: () => t("查看原因"), kind: "link", run: () => br.showFail(t("合并失败"), err.message) }],
      });
    } finally {
      running.value = false;
      pod.clear(id);
    }
  }

  // ---- undo ----
  const undo = reactive({ open: false, busy: false, snapId: "" as string | null, baseName: "", baseRev: null as number | null, revert: false, revText: "" });
  function askUndo(snapId: string | null | undefined, fallback?: { baseName: string; baseRev: number | null }) {
    const rec = recordOf(path.value);
    undo.snapId = snapId ?? rec?.snapshotId ?? null;
    undo.baseName = fallback?.baseName ?? rec?.baseName ?? br.cur.full;
    undo.baseRev = fallback?.baseRev ?? rec?.baseRev ?? br.curRev;
    undo.revert = rec?.kind === "revert";
    undo.revText = rec ? revText(rec.revs) : "";
    undo.busy = false;
    undo.open = true;
  }
  function closeUndo() {
    if (!undo.busy) undo.open = false;
  }
  async function doUndo() {
    const p = path.value;
    const id = undo.snapId;
    if (!p || !id || undo.busy) return;
    undo.busy = true;
    const view = useWsViewStore();
    try {
      const r = await mergeUndo(p, id);
      // 文件行向左收起，错开 30ms，最多 6 行
      const rows = (wc.snap(p)?.items ?? []).filter((x) => (x.status_code || x.status) !== "unversioned").slice(0, 6).map((x) => x.path);
      rows.forEach((f, i) => window.setTimeout(() => (view.leaving = new Set([...view.leaving, f])), reduced() ? 0 : i * 30));
      await sleep(reduced() ? 120 : 220 + rows.length * 30);
      view.leaving = new Set();
      undo.open = false;
      undo.busy = false;
      const bad = r.failed.length;
      if (!bad) {
        dropRecord(p);
        clearRejection(p);
        pod.clear("commit-rejected");
        pod.clear(`revert-done:${p}`);
      }
      await wc.refresh(p);
      view.stamp++;
      void tm.reload({ quiet: true });
      const snapId = r.new_snapshot_id;
      pod.result({
        wcPath: p,
        tone: bad ? "warn" : "ok",
        persistent: bad > 0,
        ttl: 5000,
        title: bad
          ? undo.revert ? () => t("退回操作前没有完全完成，{n} 个文件没有处理", { n: bad }) : () => t("撤销合并没有完全完成，{n} 个文件没有处理", { n: bad })
          : undo.revert ? () => t("已退回到撤销之前") : () => t("已撤销合并"),
        sub: bad ? r.failed[0] : (() => { const baseRev = undo.baseRev ?? br.curRev ?? ""; return () => t("工作副本回到 r{baseRev}，没有本地改动", { baseRev }); })(),
        buttons: snapId ? [{ label: () => t("在时光机里看"), kind: "link", run: () => void tm.openDrawer({ snapId }) }] : [],
      });
    } catch (e) {
      undo.busy = false;
      undo.open = false;
      const err = toCommandError(e);
      pod.result({
        wcPath: p,
        tone: "err",
        persistent: true,
        title: undo.revert ? () => t("退回操作前失败") : () => t("撤销合并失败"),
        sub: err.message.split("\n")[0],
        buttons: [{ label: () => t("查看原因"), kind: "link", run: () => br.showFail(t("撤销合并失败"), err.message, () => askUndo(id)) }],
      });
    }
  }

  // ---- commit: merge message, rejection ----
  const rejections = ref<Record<string, Rejection>>({});
  const rejDlg = reactive({ open: false });
  const rejectionOf = (p: string | null | undefined) => (p ? rejections.value[p] ?? null : null);

  async function usernameFor(url: string | null | undefined): Promise<string> {
    try {
      const host = new URL(url ?? "").hostname;
      const list = await svnAuthList();
      return list.find((a) => {
        try {
          return new URL(a.server).hostname === host;
        } catch {
          return false;
        }
      })?.username ?? "";
    } catch {
      return "";
    }
  }
  /** Called by the commit page when svn refuses: returns true when it is an authz / hook rejection. */
  async function reject(p: string, err: CommandError): Promise<boolean> {
    if (err.kind !== "authz_denied" && err.kind !== "hook_rejected") return false;
    const target = (() => {
      const url = ws.list.find((w) => w.path === p)?.url ?? "";
      const root = br.layout?.repo_root;
      return root && url.startsWith(root) ? url.slice(root.length) || "/" : `/${refOf(url).full}`;
    })();
    const user = await usernameFor(ws.list.find((w) => w.path === p)?.url);
    rejections.value = { ...rejections.value, [p]: { kind: err.kind === "authz_denied" ? "authz" : "hook", message: err.message, hook: err.hook_output ?? "", hookName: err.hook_name ?? null, fault: err.hook_fault ?? null, target, user } };
    rejDlg.open = true;
    return true;
  }
  function clearRejection(p: string) {
    const { [p]: _gone, ...rest } = rejections.value;
    rejections.value = rest;
    if (!Object.keys(rest).length) rejDlg.open = false;
  }
  /** The text a user can send to an administrator. */
  function adminNote(p: string): string {
    const rj = rejectionOf(p);
    const rec = recordOf(p);
    if (!rj) return "";
    const reason = rj.kind === "authz" ? t("没有 {target} 的写权限（authz）", { target: rj.target }) : rj.fault ? faultText(rj.fault) : reasonText(rj.hookName);
    const lines: string[] = [];
    if (rec) {
      lines.push(rec.kind === "revert" ? t("请帮忙在 {baseName} 上撤销 {revs}。", { baseName: rec.baseName, revs: revText(rec.revs) }) : t("请帮忙把 {sourceName} 合并到 {baseName}。", { sourceName: rec.sourceName, baseName: rec.baseName }));
      if (rec.repoRoot) lines.push(t("仓库：{repoRoot}", { repoRoot: rec.repoRoot }));
      lines.push(t("版本：{revs}（{count} 个）", { revs: revText(rec.revs), count: rec.count }));
      lines.push(t("命令：{command}", { command: rec.command }));
      lines.push(t("我这边基于：{base}", { base: rec.baseRev ? `${rec.baseName} r${rec.baseRev}` : rec.baseName }));
    } else {
      lines.push(t("我的提交被服务器拒绝了，请帮忙看一下。"));
      if (br.layout?.repo_root) lines.push(t("仓库：{repo_root}", { repo_root: br.layout.repo_root }));
      lines.push(t("提交到：{target}", { target: rj.target }));
    }
    lines.push(t("被拒原因：{reason}", { reason }));
    if (rj.user) lines.push(t("提交人：{user}", { user: rj.user }));
    return lines.join("\n");
  }
  /** 撤销结果被钩子拒绝：复制钩子的原始输出。 */
  async function copyHook() {
    const p = path.value;
    const rj = rejectionOf(p);
    await copyText(rj ? rj.hook || rj.message : "");
    pod.result({ wcPath: p, tone: "ok", ttl: 4000, title: () => t("已复制钩子输出"), sub: () => t("可以直接粘贴给发布负责人") });
    rejDlg.open = false;
  }
  async function copyAdminNote() {
    const p = path.value;
    await copyText(adminNote(p));
    pod.result({
      wcPath: p,
      tone: "ok",
      ttl: 6000,
      title: () => t("已复制给管理员的说明"),
      sub: () => t("可以直接粘贴到聊天或邮件里"),
      buttons: recordOf(p) ? [{ label: () => t("撤销这次合并"), kind: "link", run: () => askUndo(recordOf(p)?.snapshotId) }] : [],
    });
    rejDlg.open = false;
  }
  /** After a successful commit: forget the merge and the rejection, return the record for the message. */
  function commitDone(p: string): MergeRecord | null {
    const rec = recordOf(p);
    if (rec) dropRecord(p);
    clearRejection(p);
    return rec;
  }

  return {
    records,
    current,
    recordOf,
    setRecord,
    dropRecord,
    running,
    panel,
    src,
    srcItem,
    target,
    revsArg,
    count,
    command,
    block,
    canMerge,
    mergedRevs,
    openPanel,
    closePanel,
    loadPrecheck,
    loadEligible,
    setSource,
    setMode,
    togglePick,
    openPreview,
    updateFirst,
    stashFirst,
    goResolve,
    goCommit,
    runMerge,
    undo,
    askUndo,
    closeUndo,
    doUndo,
    rejections,
    rejDlg,
    rejectionOf,
    reject,
    clearRejection,
    adminNote,
    copyAdminNote,
    copyHook,
    commitDone,
  };
});
