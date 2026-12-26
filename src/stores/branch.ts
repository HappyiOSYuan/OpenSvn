import { postCommitPod } from "../utils/postCommit";
import { defineStore } from "pinia";
import { computed, reactive, ref, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { branchCreate, onSvnProgress, repoBranches, repoLayout, repoList, repoRevExists, svnCancel, svnSwitch, switchUndo, toCommandError } from "../api/svn";
import type { BranchItem, CommandError, RepoBranches, RepoLayout, RepoListEntry, RestoreChoice, SwitchResult } from "../api/types";
import { copyText } from "../utils/clipboard";
import { BAD_NAME, refOf, type RefName } from "../utils/branch";
import { categoryOf } from "../utils/wc";
import { usePodStore } from "./pod";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { t } from "../i18n";

const NET_RE = /E170013|E731001|E670002|E670003|E670008|Unable to connect|No such host|timed out|nodename nor servname/i;
const revMissing = () => t("这个版本不存在");
const DENIED_RE = /E220004|E175013|E195023|Access denied|403|Forbidden|authorization failed/i;

/** Hash routing: stores have no router, the hash is the router. */
export const goto = (to: string) => {
  window.location.hash = `#${to}`;
};
const lineName = (line: string) => line.replace(/^[ADUCGEMR\s>-]{1,6}\s+/, "").trim() || line;
const byDate = (a: BranchItem, b: BranchItem) => (a.date < b.date ? 1 : a.date > b.date ? -1 : b.rev - a.rev);
const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));
const reduced = () => document.documentElement.classList.contains("rm");

/** 分支、标签、切换（branches handoff 2.2 - 2.5）：分支列表、分支菜单、切换、新建对话框。合并在 merge store。 */
export const useBranchStore = defineStore("branch", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();
  const tm = useTmStore();

  // ---- layout and branch list ----
  const layout = ref<RepoLayout | null>(null);
  const repo = ref<RepoBranches | null>(null);
  const phase = ref<"idle" | "loading" | "ready" | "error">("idle");
  const loadError = ref("");
  let seq = 0;
  let repoFor = "";

  const path = computed(() => ws.currentPath ?? "");
  const cur = computed<RefName>(() => refOf(layout.value?.current.url ?? ws.current?.url ?? ws.current?.branch));
  const curUrl = computed(() => layout.value?.current.url ?? ws.current?.url ?? "");
  const curRev = computed(() => (path.value ? wc.snap(path.value)?.revision ?? ws.current?.revision ?? null : null));
  const snapItems = computed(() => wc.snap(path.value)?.items ?? []);
  const localCount = computed(() =>
    snapItems.value.filter((s) => {
      const c = s.status_code || s.status;
      return c !== "unversioned" && c !== "ignored" && c !== "external";
    }).length,
  );
  const conflictCount = computed(() => {
    const n = snapItems.value.filter((s) => categoryOf(s) === "conflict").length;
    return n || (ws.currentMeta?.conflicts ?? 0);
  });
  const hasLocal = computed(() => localCount.value > 0);

  async function loadLayout() {
    const p = path.value;
    if (!p) {
      layout.value = null;
      return;
    }
    try {
      const l = await repoLayout(p);
      if (path.value === p) layout.value = l;
    } catch {
      /* the workspace entry still names the branch */
    }
  }
  async function loadRepo(refresh = false) {
    const p = path.value;
    if (!p) return;
    const my = ++seq;
    phase.value = "loading";
    loadError.value = "";
    try {
      await loadLayout();
      const r = await runWithAuth((c) => repoBranches(p, refresh, c));
      if (my !== seq) return;
      repo.value = r;
      repoFor = p;
      phase.value = "ready";
    } catch (e) {
      if (my !== seq) return;
      phase.value = "error";
      loadError.value = toCommandError(e).message;
    }
  }
  watch(
    () => ws.current?.url,
    () => void loadLayout(),
  );

  const isCurrent = (b: BranchItem) => !!curUrl.value && (curUrl.value === b.url || curUrl.value.startsWith(`${b.url}/`));
  const otherWcsOf = (b: BranchItem) => ws.list.filter((w) => w.path !== path.value && !!w.url && (w.url === b.url || w.url.startsWith(`${b.url}/`)));
  /** The repository's real HEAD ("最新 rN"), not the last change of one branch. */
  const head = computed(() => repo.value?.head ?? null);
  const projectRoot = computed(() => repo.value?.project_root ?? layout.value?.project_root ?? null);
  /** The branch / tag / trunk item for a URL, if the list has it. */
  const itemOf = (url: string) => repo.value?.items.find((b) => b.url === url) ?? null;

  // ---- history: which branch's log is shown ----
  const histView = ref<BranchItem | null>(null);

  // ---- the branch menu ----
  const menu = reactive({
    open: false,
    mode: "switch" as "switch" | "history",
    step: "list" as "list" | "confirm",
    dir: "fwd" as "fwd" | "back",
    q: "",
    hi: 0,
    allTags: false,
    target: null as BranchItem | null,
    revMode: "head" as "head" | "rev",
    rev: "",
    revErr: "",
    checking: false,
    left: 0,
    top: 0,
    bottom: 0,
    place: "below" as "below" | "above",
    width: 360,
  });

  const groups = computed(() => {
    const items = repo.value?.items ?? [];
    const q = menu.q.trim().toLowerCase();
    const hit = (b: BranchItem) => !q || b.name.toLowerCase().includes(q) || b.author.toLowerCase().includes(q);
    const trunk = items.filter((b) => b.kind === "trunk" && hit(b));
    const branches = items.filter((b) => b.kind === "branch" && hit(b)).sort(byDate);
    const tagsAll = items.filter((b) => b.kind === "tag" && hit(b)).sort(byDate);
    const tags = menu.allTags || q ? tagsAll : tagsAll.slice(0, 3);
    return { trunk, branches, tags, hiddenTags: tagsAll.length - tags.length, tagTotal: tagsAll.length };
  });
  const flat = computed(() => [...groups.value.trunk, ...groups.value.branches, ...groups.value.tags]);

  function place(el: Element | null) {
    const narrow = window.innerWidth < 1100;
    menu.width = narrow ? 320 : 360;
    if (!el) {
      menu.place = "below";
      menu.left = 24;
      menu.top = 64;
      return;
    }
    const r = el.getBoundingClientRect();
    if (r.top > window.innerHeight * 0.55) {
      menu.place = "above";
      menu.left = Math.max(8, Math.min(r.left + r.width / 2 - menu.width / 2, window.innerWidth - menu.width - 8));
      menu.bottom = window.innerHeight - r.top + 8;
    } else {
      menu.place = "below";
      menu.left = Math.max(8, Math.min(r.left, window.innerWidth - menu.width - 8));
      menu.top = r.bottom + 6;
    }
  }
  function openMenu(el: Element | null, mode: "switch" | "history" = "switch") {
    if (!path.value) return;
    if (menu.open) {
      const same = menu.mode === mode;
      closeMenu();
      if (same) return;
    }
    place(el);
    menu.mode = mode;
    menu.step = "list";
    menu.q = "";
    menu.allTags = false;
    menu.target = null;
    menu.open = true;
    pod.pushOverlay();
    if (phase.value === "idle" || phase.value === "error" || repoFor !== path.value) void loadRepo();
    menu.hi = Math.max(0, flat.value.findIndex(isCurrent));
  }
  function closeMenu() {
    if (!menu.open) return;
    menu.open = false;
    menu.target = null;
    pod.popOverlay();
  }
  /** ⌘B / Ctrl+B: open from the sidebar chip, else from the status pod. */
  function toggleMenuByKey() {
    if (document.querySelector(".dlg-root")) return;
    if (menu.open) return closeMenu();
    const vis = (e: Element | null) => (e && (e as HTMLElement).offsetParent !== null ? e : null);
    const el = vis(document.querySelector("[data-br-chip]")) ?? vis(document.querySelector(".pod .br-lk")) ?? document.querySelector(".side");
    openMenu(el, "switch");
  }
  function pick(b: BranchItem) {
    if (menu.mode === "history") {
      if (!isCurrent(b)) histView.value = b;
      closeMenu();
      return;
    }
    if (isCurrent(b)) return closeMenu();
    menu.dir = "fwd";
    menu.target = b;
    menu.revMode = "head";
    menu.rev = "";
    menu.revErr = "";
    menu.step = "confirm";
  }
  function backToList() {
    menu.dir = "back";
    menu.step = "list";
    menu.target = null;
  }
  watch(
    () => [menu.q, groups.value.trunk.length + groups.value.branches.length + groups.value.tags.length],
    () => {
      menu.hi = Math.min(Math.max(0, menu.hi), Math.max(0, flat.value.length - 1));
    },
  );
  watch(
    () => menu.q,
    () => (menu.hi = 0),
  );

  watch(
    path,
    () => {
      seq++;
      repo.value = null;
      repoFor = "";
      phase.value = "idle";
      histView.value = null;
      closeMenu();
      void loadLayout();
    },
    { immediate: true },
  );

  // ---- switching ----
  const switching = ref<{ path: string; name: string } | null>(null);
  /** The working copy whose card flashes after a switch. */
  const lit = ref<string | null>(null);
  const fail = reactive({ open: false, title: "", desc: "", message: "", retry: null as null | (() => void) });
  function showFail(title: string, message: string, retry?: () => void, desc = "") {
    Object.assign(fail, { open: true, title, desc, message, retry: retry ?? null });
  }

  async function refreshAfter(p: string) {
    await ws.load().catch(() => undefined);
    await wc.refresh(p);
    await loadLayout();
    useWsViewStore().stamp++;
    lit.value = p;
    window.setTimeout(() => {
      if (lit.value === p) lit.value = null;
    }, 400);
    void loadRepo(true);
  }

  async function runSwitch(o: { url: string; rev?: number | null; created?: boolean }): Promise<boolean> {
    const p = path.value;
    if (!p || switching.value) return false;
    const to = refOf(o.url);
    const from = cur.value;
    const local = localCount.value;
    const id = `switch:${p}`;
    switching.value = { path: p, name: to.full };
    pod.task({
      id,
      wcPath: p,
      title: () => t("正在切换到 {full}", { full: to.full }),
      sub: local ? () => t("正在存 {local} 个文件的快照", { local }) : () => t("正在记下当前位置"),
      sideText: () => t("正在切换到 {name}…", { name: to.name }),
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("switch").catch(() => undefined) }],
    });
    let off: (() => void) | null = null;
    try {
      off = await onSvnProgress((e) => {
        if (e.op === "switch") pod.progress(id, null, lineName(e.line)); // svn 的原文，不翻译
      });
      const r = await runWithAuth((c) => svnSwitch(p, o.url, o.rev ?? null, false, c));
      off?.();
      off = null;
      pod.clear(id);
      await refreshAfter(p);
      afterSwitch(p, r, to, local, !!o.created);
      return true;
    } catch (e) {
      off?.();
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted") return false;
      await switchFailed(p, err, from, to, o);
      return false;
    } finally {
      switching.value = null;
      pod.clear(id);
    }
  }

  function afterSwitch(p: string, r: SwitchResult, to: RefName, local: number, created: boolean) {
    const n = r.conflicts.length;
    const snapId = r.snapshot_id;
    if (n) {
      pod.result({
        id: `switch-done:${p}`,
        wcPath: p,
        tone: "warn",
        persistent: true,
        title: created ? () => t("已创建并切换到 {full}，{n} 个文件有冲突", { full: to.full, n }) : () => t("已切换到 {full}，{n} 个文件有冲突", { full: to.full, n }),
        sub: () => t("{file}：你的改动和 {name} 的内容落在同一处", { file: r.conflicts[0].split("/").pop() ?? "", name: to.name }),
        buttons: [
          ...(snapId ? [{ label: () => t("在时光机里看"), kind: "link" as const, run: () => void tm.openDrawer({ snapId }) }] : []),
          { label: () => t("去解决"), kind: "primary" as const, run: () => goto("/conflict") },
        ],
      });
      return;
    }
    const title = created ? () => t("已创建并切换到 {full}", { full: to.full }) : () => t("已切换到 {full}", { full: to.full });
    const sub = local ? () => t("r{revision}，{local} 个本地改动已带过来", { revision: r.revision, local }) : () => t("r{revision}，工作副本没有本地改动", { revision: r.revision });
    if (snapId) {
      pod.undo({
        wcPath: p,
        title,
        sub,
        onUndo: () => void tm.openDrawer({ snapId, step: "undo" }),
        onView: () => void tm.openDrawer({ snapId }),
      });
    } else pod.result({ wcPath: p, tone: "ok", title, sub, ttl: 6000 });
  }

  async function switchFailed(p: string, err: CommandError, from: RefName, to: RefName, o: { url: string; rev?: number | null; created?: boolean }) {
    const net = NET_RE.test(err.message);
    const snapId = err.snapshot_id ?? null;
    const retry = () => void runSwitch(o);
    if (err.kind === "cancelled" && !snapId) {
      pod.result({ wcPath: p, tone: "warn", title: () => t("已取消切换"), sub: () => t("工作副本没有变化") });
      return;
    }
    if (snapId) {
      await refreshAfter(p);
      pod.result({
        id: `switch-fail:${p}`,
        wcPath: p,
        tone: "err",
        persistent: true,
        title: err.kind === "cancelled" ? () => t("切换已取消，没有做完") : net ? () => t("切换中断了：没能连接服务器") : () => t("切换中断了"),
        sub: () => t("工作副本停在两个分支之间，可以撤销切换"),
        buttons: [
          { label: () => t("查看原因"), kind: "link", run: () => showFail(t("切换中断了"), err.message) },
          { label: () => t("撤销切换"), kind: "primary", run: () => void tm.openDrawer({ snapId, step: "undo" }) },
        ],
      });
      return;
    }
    pod.result({
      id: `switch-fail:${p}`,
      wcPath: p,
      tone: "err",
      persistent: true,
      title: net ? () => t("切换失败：没能连接服务器") : () => t("切换失败"),
      sub: () => t("工作副本没有变化，仍在 {full}", { full: from.full }),
      buttons: [
        { label: () => t("查看原因"), kind: "link", run: () => showFail(t("切换失败"), err.message, retry, t("没能切换到 {full}，工作副本没有变化。下面是 svn 的输出。", { full: to.full })) },
        { label: () => t("重试"), kind: "primary", run: () => { pod.clear(`switch-fail:${p}`); retry(); } },
      ],
    });
  }

  async function confirmSwitch() {
    const item = menu.target;
    if (!item) return;
    const rev = menu.revMode === "rev" && /^\d+$/.test(menu.rev) ? Number(menu.rev) : null;
    if (rev != null) {
      menu.revErr = "";
      menu.checking = true;
      try {
        const ok = await runWithAuth((c) => repoRevExists(item.url, rev, c));
        if (!ok) {
          menu.revErr = revMissing();
          return;
        }
      } catch (e) {
        const err = toCommandError(e);
        if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
        menu.revErr = t("没能确认这个版本是否存在，请检查网络后重试");
        return;
      } finally {
        menu.checking = false;
      }
    }
    closeMenu();
    await runSwitch({ url: item.url, rev });
  }

  /** 撤销切换（时光机抽屉里的确认步骤）：回到原路径原版本，写回切换前的本地改动。 */
  async function undoSwitch(snapId: string, choices: Record<string, RestoreChoice> = {}) {
    const p = path.value;
    const sum = tm.list.find((s) => s.id === snapId);
    if (!p || !sum || tm.busy) return;
    const from = refOf(sum.switch?.from_url ?? "");
    const fromRev = sum.switch?.from_rev ?? sum.base_rev;
    const id = `undo-switch:${p}`;
    tm.busy = "undo";
    tm.open = false;
    pod.task({ id, wcPath: p, title: () => t("正在撤销切换：回到 {full}", { full: from.full }), sideText: () => t("正在回到 {name}…", { name: from.name }), buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("undo_switch").catch(() => undefined) }] });
    let off: (() => void) | null = null;
    try {
      off = await onSvnProgress((e) => {
        if (e.op === "undo_switch") pod.progress(id, null, lineName(e.line));
      });
      const r = await runWithAuth((c) => switchUndo(p, snapId, choices, c));
      off?.();
      off = null;
      pod.clear(id);
      tm.busy = "";
      await refreshAfter(p);
      void tm.reload({ quiet: true });
      if (r.cancelled) {
        pod.result({ wcPath: p, tone: "warn", title: () => t("已取消撤销切换"), sub: () => t("工作副本现在在 r{revision}", { revision: r.revision }) });
        return;
      }
      const viewId = r.new_snapshot_id ?? snapId;
      const view = [{ label: () => t("在时光机里看"), kind: "link" as const, run: () => void tm.openDrawer({ snapId: viewId }) }];
      if (r.conflicts.length || r.failed) {
        pod.result({
          wcPath: p,
          tone: "warn",
          persistent: true,
          title: () => t("已切回 {full}，{failed} 个文件的本地改动没有写回", { full: from.full, failed: r.failed + r.conflicts.length }),
          sub: `r${r.revision}`,
          buttons: view,
        });
        return;
      }
      pod.result({ wcPath: p, tone: "ok", title: () => t("已切回 {full}", { full: from.full }), sub: () => t("r{revision}，写回了切换前 {restored} 个文件的本地改动", { revision: r.revision, restored: r.restored }), buttons: view, ttl: 5000 });
    } catch (e) {
      off?.();
      pod.clear(id);
      tm.busy = "";
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
      if (err.kind === "cancelled") {
        pod.result({ wcPath: p, tone: "warn", title: () => t("已取消撤销切换") });
        return;
      }
      const net = NET_RE.test(err.message);
      pod.result({
        wcPath: p,
        tone: "err",
        persistent: true,
        title: net ? () => t("撤销切换失败：没能连接服务器") : () => t("撤销切换失败"),
        sub: () => t("工作副本没有变化，快照还在（{full} r{fromRev}）", { full: from.full, fromRev }),
        buttons: [
          { label: () => t("查看原因"), kind: "link", run: () => showFail(t("撤销切换失败"), err.message, () => void undoSwitch(snapId, choices)) },
          { label: () => t("重试"), kind: "primary", run: () => void undoSwitch(snapId, choices) },
        ],
      });
    }
  }

  // ---- 仓库浏览（对话框内缓存，只在展开时请求）----
  const browse = reactive({ cache: {} as Record<string, RepoListEntry[]>, loading: {} as Record<string, boolean>, errors: {} as Record<string, string> });
  function resetBrowse() {
    browse.cache = {};
    browse.loading = {};
    browse.errors = {};
  }
  async function listDir(url: string) {
    if (browse.cache[url] || browse.loading[url]) return;
    browse.loading[url] = true;
    delete browse.errors[url];
    try {
      const list = await runWithAuth((c) => repoList(url, c));
      browse.cache[url] = list.filter((e) => e.kind === "dir");
    } catch (e) {
      browse.errors[url] = toCommandError(e).message;
    } finally {
      browse.loading[url] = false;
    }
  }

  // ---- 新建分支 / 标签 ----
  const nb = reactive({
    open: false,
    kind: "branch" as "branch" | "tag",
    srcUrl: "",
    srcName: "",
    srcIsWc: true,
    srcMenu: false,
    browse: null as null | "src" | "dir",
    dirMenu: false,
    revMode: "head" as "head" | "wc" | "rev",
    rev: "",
    revErr: "",
    dirUrl: "",
    dirChosen: false,
    dirParents: false,
    name: "",
    message: "",
    msgTouched: false,
    switchAfter: false,
    phase: "form" as "form" | "running",
    err: "",
    raw: "",
    nameErr: "",
  });

  /** Full sentences for each kind: the word cannot be slotted into an English one. */
  const byKind = <V,>(tag: V, branch: V): V => (nb.kind === "tag" ? tag : branch);
  const kindWord = computed(() => byKind(t("标签", { ctx: "kind" }), t("分支", { ctx: "kind" })));
  const nbMissing = computed(() => !!repo.value && (nb.kind === "branch" ? !repo.value.has_branches_dir : !repo.value.has_tags_dir));
  const defaultParent = computed(() => {
    const dir = nb.kind === "branch" ? "branches" : "tags";
    const fromLayout = nb.kind === "branch" ? layout.value?.branches_url : layout.value?.tags_url;
    if (fromLayout) return fromLayout;
    return projectRoot.value ? `${projectRoot.value}/${dir}` : null;
  });
  /** The directory the new one is created in; null until the user picks one. */
  const nbDir = computed<string | null>(() => {
    if (nb.dirChosen) return nb.dirUrl;
    if (nbMissing.value) return null;
    return defaultParent.value;
  });
  const nbDirLabel = computed(() => {
    const d = nbDir.value;
    if (!d) return t("选择目录");
    const root = projectRoot.value;
    return root && d.startsWith(`${root}/`) ? `${d.slice(root.length + 1)}/` : `${d.split("/").pop()}/`;
  });
  const nbToUrl = computed(() => (nbDir.value ? `${nbDir.value}/${nb.name.trim()}` : ""));
  const nbNameError = computed(() => {
    const n = nb.name.trim();
    if (nb.nameErr) return nb.nameErr;
    if (!n) return "";
    if (BAD_NAME.test(n)) return t("名称里不能有空格和 \\ : * ? \" < > |");
    if (nbToUrl.value && repo.value?.items.some((b) => b.url === nbToUrl.value)) return byKind(t("已经有叫 {name} 的标签", { name: n }), t("已经有叫 {name} 的分支", { name: n }));
    return "";
  });
  const nbMessage = computed(() => (nb.msgTouched ? nb.message : byKind(t("创建标签 {name}", { name: nb.name.trim() }), t("创建分支 {name}", { name: nb.name.trim() })).trim()));
  const nbHeadRev = computed(() => head.value ?? itemOf(nb.srcUrl)?.rev ?? null);
  const nbRevValid = computed(() => nb.revMode !== "rev" || /^\d+$/.test(nb.rev));
  const nbCanSubmit = computed(
    () => nb.phase === "form" && !!nb.name.trim() && !nbNameError.value && !!nbDir.value && nbRevValid.value && !!nb.srcUrl && !!nbMessage.value.trim(),
  );
  const nbCanSwitch = computed(() => nb.kind === "branch" && conflictCount.value === 0);

  function openNew(kind: "branch" | "tag" = "branch") {
    if (!path.value || nb.open) return;
    closeMenu();
    resetBrowse();
    Object.assign(nb, {
      open: true,
      kind,
      srcUrl: curUrl.value,
      srcName: cur.value.full,
      srcIsWc: true,
      srcMenu: false,
      browse: null,
      dirMenu: false,
      revMode: "head",
      rev: "",
      revErr: "",
      dirUrl: "",
      dirChosen: false,
      dirParents: false,
      name: "",
      message: "",
      msgTouched: false,
      switchAfter: false,
      phase: "form",
      err: "",
      raw: "",
      nameErr: "",
    });
    if (phase.value === "idle" || phase.value === "error" || repoFor !== path.value) void loadRepo();
  }
  function setKind(k: "branch" | "tag") {
    nb.kind = k;
    nb.dirChosen = false;
    nb.dirParents = false;
    nb.nameErr = "";
    if (k === "tag") nb.switchAfter = false;
  }
  function setSource(url: string, name: string, isWc: boolean) {
    nb.srcUrl = url;
    nb.srcName = name;
    nb.srcIsWc = isWc;
    nb.srcMenu = false;
    nb.browse = null;
    if (!isWc && nb.revMode === "wc") nb.revMode = "head";
  }
  function setDir(url: string, parents = false) {
    nb.dirUrl = url;
    nb.dirChosen = true;
    nb.dirParents = parents;
    nb.dirMenu = false;
    nb.browse = null;
    nb.nameErr = "";
  }
  function closeNew() {
    if (nb.phase === "running") return;
    nb.open = false;
    nb.srcMenu = false;
    nb.dirMenu = false;
    nb.browse = null;
  }

  async function createNew() {
    if (!nbCanSubmit.value) return;
    const p = path.value;
    const name = nb.name.trim();
    const to = nbToUrl.value;
    const switchAfter = nb.kind === "branch" && nb.switchAfter && nbCanSwitch.value;
    const fromRev = nb.revMode === "rev" ? Number(nb.rev) : nb.revMode === "wc" ? (curRev.value ?? "HEAD") : "HEAD";
    nb.err = "";
    nb.raw = "";
    nb.nameErr = "";
    nb.revErr = "";
    if (nb.revMode === "rev") {
      nb.phase = "running";
      try {
        const ok = await runWithAuth((c) => repoRevExists(nb.srcUrl, Number(nb.rev), c));
        if (!ok) {
          nb.phase = "form";
          nb.revErr = revMissing();
          return;
        }
      } catch (e) {
        nb.phase = "form";
        const err = toCommandError(e);
        if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
        nb.revErr = t("没能确认这个版本是否存在，请检查网络后重试");
        return;
      }
    }
    nb.phase = "running";
    const id = `create:${p}`;
    // 这里先记下是标签还是分支：文案之后才算，期间对话框可能已经被重新打开
    const isTag = nb.kind === "tag";
    const byKindNow = <V,>(tag: V, branch: V): V => (isTag ? tag : branch);
    pod.task({ id, wcPath: p, title: () => byKindNow(t("正在创建标签 {name}", { name }), t("正在创建分支 {name}", { name })), sub: () => t("svn copy，在服务器上完成"), sideText: () => byKindNow(t("正在创建标签…"), t("正在创建分支…")) });
    try {
      const r = await runWithAuth((c) =>
        branchCreate({
          path: p,
          kind: nb.kind,
          from_url: nb.srcUrl,
          from_rev: fromRev,
          to_url: to,
          name,
          message: nbMessage.value.trim(),
          parents: nb.dirParents,
          switch_after: switchAfter,
          credentials: c,
        }),
      );
      pod.clear(id);
      nb.phase = "form";
      nb.open = false;
      const made = refOf(r.url);
      const fromWhat = `${nb.srcName} ${nb.revMode === "rev" ? `r${nb.rev}` : nb.revMode === "wc" && curRev.value ? `r${curRev.value}` : nbHeadRev.value ? `r${nbHeadRev.value}` : ""}`.trim();
      void loadRepo(true);
      if (r.switched) {
        await refreshAfter(p);
        afterSwitch(p, r.switched, made, localCount.value, true);
        if (r.server_message || r.post_commit_warning) pod.result({ id: `create-post:${p}`, wcPath: p, title: "", ...postCommitPod(r, () => byKindNow(t("已创建标签 {full}，r{revision}", { full: made.full, revision: r.revision }), t("已创建分支 {full}，r{revision}", { full: made.full, revision: r.revision }))) });
        return;
      }
      if (r.switch_error) {
        pod.result({
          wcPath: p,
          tone: "warn",
          persistent: true,
          title: () => byKindNow(t("已创建标签 {full}，但没能切换过去", { full: made.full }), t("已创建分支 {full}，但没能切换过去", { full: made.full })),
          sub: r.switch_error.message.split("\n")[0],
          buttons: [{ label: () => t("切换过去"), kind: "primary", run: () => void runSwitch({ url: r.url, created: true }) }],
        });
        return;
      }
      pod.result({
        id: `create-done:${p}`,
        wcPath: p,
        tone: "ok",
        ttl: 6000,
        title: () => byKindNow(t("已创建标签 {full}", { full: made.full }), t("已创建分支 {full}", { full: made.full })),
        sub: () => t("r{revision}，从 {fromWhat} 复制", { revision: r.revision, fromWhat }),
        buttons: [
          ...(nb.kind === "branch" && conflictCount.value === 0 ? [{ label: () => t("切换过去"), kind: "primary" as const, run: () => void runSwitch({ url: r.url, created: true }) }] : []),
          { label: () => t("复制地址"), kind: "link" as const, run: () => void copyAddress(r.url) },
        ],
        ...postCommitPod(r, () => byKindNow(t("已创建标签 {full}，r{revision}", { full: made.full, revision: r.revision }), t("已创建分支 {full}，r{revision}", { full: made.full, revision: r.revision }))),
      });
    } catch (e) {
      pod.clear(id);
      nb.phase = "form";
      const err = toCommandError(e);
      if (err.kind === "auth_required" || err.kind === "cert_untrusted") return;
      if (err.kind === "invalid_name") nb.nameErr = t("名称里不能有空格和 \\ : * ? \" < > |");
      else if (err.kind === "duplicate_name") nb.nameErr = byKind(t("已经有叫 {name} 的标签", { name }), t("已经有叫 {name} 的分支", { name }));
      else {
        nb.raw = err.message.split("\n").filter(Boolean).pop() ?? err.message;
        nb.err =
          err.kind === "authz_denied" || DENIED_RE.test(err.message)
            ? byKind(t("没有权限在 {value} 下创建标签。", { value: nbDirLabel.value }), t("没有权限在 {value} 下创建分支。", { value: nbDirLabel.value }))
            : NET_RE.test(err.message)
              ? t("没能连接服务器，什么都没有创建。")
              : err.kind === "not_found"
                ? t("服务器上找不到来源或目标目录。")
                : byKind(t("没能创建标签，服务器上什么都没有改。"), t("没能创建分支，服务器上什么都没有改。"));
      }
    }
  }
  async function copyAddress(url: string) {
    await copyText(url);
    pod.result({ tone: "ok", title: () => t("已复制地址"), sub: url, wcPath: null, ttl: 3000 });
  }

  return {
    layout,
    repo,
    phase,
    loadError,
    path,
    cur,
    curUrl,
    curRev,
    localCount,
    hasLocal,
    conflictCount,
    head,
    projectRoot,
    histView,
    menu,
    groups,
    flat,
    switching,
    lit,
    fail,
    browse,
    nb,
    kindWord,
    nbMissing,
    nbDir,
    nbDirLabel,
    nbToUrl,
    nbNameError,
    nbMessage,
    nbHeadRev,
    nbCanSubmit,
    nbCanSwitch,
    nbRevValid,
    loadLayout,
    loadRepo,
    isCurrent,
    otherWcsOf,
    itemOf,
    openMenu,
    closeMenu,
    toggleMenuByKey,
    pick,
    backToList,
    confirmSwitch,
    runSwitch,
    undoSwitch,
    showFail,
    resetBrowse,
    listDir,
    openNew,
    setKind,
    setSource,
    setDir,
    closeNew,
    createNew,
    copyAddress,
    sleep,
    reduced,
  };
});
