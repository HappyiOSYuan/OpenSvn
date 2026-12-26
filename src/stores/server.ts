import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import type { Router } from "vue-router";
import * as api from "../api/server";
import { onHostKeyProblem } from "../api/server";
import { onSvnProgress, svnCheckout, toCommandError } from "../api/svn";
import type {
  AdminPathKind,
  AdminRepo,
  AdminRepoInfo,
  AuthzBackup,
  AuthzParsed,
  AuthzPreview,
  AuthzRule,
  AuthzSnapshot,
  BackupEntry,
  BackupProgress,
  CommandError,
  CreatedCredential,
  HookConfig,
  HookPreview,
  HookSelftest,
  HookStatus,
  ServerNode,
  SshFingerprint,
  SshNodeDraft,
  SshProbeStep,
  ServerStatus,
  ServerToolsReport,
  UsersOverview,
} from "../api/types";
import { copyText } from "../utils/clipboard";
import { formatBytes } from "../utils/format";
import { usePodStore } from "./pod";
import { useUiStore } from "./ui";
import { useWorkspaceStore } from "./workspace";
import { clauses, listText } from "../i18n";
import { getLang, t, type LiveText } from "../i18n";

/** Where a remote node (SSH) is: `idle` (not asked for in this run), `connecting`, `ok` or `down` (could not connect). */
export type NodeConn = "idle" | "ok" | "down" | "connecting";

const SETUP_KEY = "opensvn.server.setup";
/** Values that cross the Electron bridge must not be Vue proxies. */
export const plain = <T>(v: T): T => JSON.parse(JSON.stringify(v ?? null)) as T;

export type LocalState = "loading" | "nf" | "setup" | "stopped" | "starting" | "running" | "busy" | "external";
export type RepoTab = "info" | "acl" | "hook" | "bak";

/** Which dialog (or review sheet) is open; one at a time. */
export type SrvDialog =
  | { kind: "conf" }
  | { kind: "autostart" }
  | { kind: "firewall" }
  | { kind: "newRepo"; name?: string }
  | { kind: "delRepo" }
  | { kind: "userAdd" }
  | { kind: "userCreated"; cred: CreatedCredential; groups: string[] }
  | { kind: "userReset"; user: string }
  | { kind: "userDel"; user: string }
  | { kind: "userDisable"; user: string }
  | { kind: "userEnable"; user: string }
  | { kind: "groupAdd" }
  | { kind: "connect"; user: string; password?: string }
  | { kind: "review"; rollback?: { id: string; time: number | null } }
  | { kind: "protect" }
  | { kind: "addPath" }
  | { kind: "hookInstall" }
  | { kind: "hookUninstall" }
  | { kind: "restore"; entry: BackupEntry }
  | { kind: "bakWhy"; entry: BackupEntry }
  | { kind: "bakDelete"; entry: BackupEntry }
  | { kind: "nodeForm"; edit?: string }
  | { kind: "nodeScan" }
  | { kind: "nodeRename" }
  | { kind: "nodeRemove" }
  | { kind: "fingerprint"; host: string; sshPort: number; fp: SshFingerprint; old?: SshFingerprint | null; /** the add / edit flow tries again after trusting */ flow: boolean }
  | { kind: "remoteErr"; title: LiveText; err: CommandError };

const accessRank = { "": 0, r: 1, rw: 2 } as const;
export const ACCESS_LABEL: Record<string, string> = {
  get rw() {
    return t("读写");
  },
  get r() {
    return t("只读");
  },
  get ""() {
    return t("无权限");
  },
};

export interface Cell {
  /** The value that applies (own rule, or the nearest ancestor's). */
  v: "rw" | "r" | "";
  /** True when this path has no rule of its own for the principal. */
  inh: boolean;
  from: string | null;
  /** Shown in one repository's view, but the rule is in `[/path]`: it is every repository's. */
  global?: boolean;
}

export const parentOf = (p: string): string | null => (p === "/" ? null : p.lastIndexOf("/") === 0 ? "/" : p.slice(0, p.lastIndexOf("/")));
/** A folder is followed by what is inside it: compared one level at a time, so `/a-b` cannot come between `/a` and `/a/x`. */
function comparePaths(a: string, b: string): number {
  const x = a.split("/").filter(Boolean);
  const y = b.split("/").filter(Boolean);
  for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i].localeCompare(y[i]) || (x[i] < y[i] ? -1 : 1);
  return x.length - y.length;
}
export const sortPaths = (ps: string[]) => [...ps].sort(comparePaths);

export const useServerStore = defineStore("server", () => {
  const pod = usePodStore();
  const nodes = ref<ServerNode[]>([]);
  /** Not remembered between runs: a remote node is connected only when the user goes to it. */
  const nodeId = ref(api.LOCAL_NODE);
  const nid = () => nodeId.value;
  const node = computed<ServerNode | null>({
    get: () => nodes.value.find((n) => n.id === nodeId.value) ?? null,
    set: (v) => {
      if (!v) return;
      const at = nodes.value.findIndex((n) => n.id === v.id);
      if (at >= 0) nodes.value.splice(at, 1, v);
      else nodes.value.push(v);
    },
  });
  const isRemote = computed(() => node.value?.kind === "ssh");
  /** Connection state of every remote node used in this run (only the one in use is ever connected). */
  const conn = ref<Record<string, { state: NodeConn; error: CommandError | null }>>({});
  const connOf = (id: string) => conn.value[id]?.state ?? "idle";
  const nodeConn = computed<NodeConn>(() => (isRemote.value ? connOf(nodeId.value) : "ok"));
  const connError = computed(() => conn.value[nodeId.value]?.error ?? null);
  /** The last error with a command or a path to show (remote_permission, server_busy, tool_missing). */
  const fixErr = ref<CommandError | null>(null);
  const tools = ref<ServerToolsReport | null>(null);
  const status = ref<ServerStatus | null>(null);
  const repos = ref<AdminRepo[]>([]);
  const loaded = ref(false);
  const loadError = ref<CommandError | null>(null);
  const starting = ref(false);
  const setupDone = ref(localStorage.getItem(SETUP_KEY) === "1");
  /** Seconds svnserve has been up, ticking from the last status read. */
  const dlg = ref<SrvDialog | null>(null);
  const tabNow = ref<RepoTab>("info");
  /** Set by the hooks page: false = it has unsaved work and calls `go` itself if the user lets it. */
  let tabGuard: ((go: () => void) => boolean) | null = null;
  const tab = computed<RepoTab>({
    get: () => tabNow.value,
    set: (v) => {
      if (v === tabNow.value) return;
      if (tabNow.value === "hook" && tabGuard && !tabGuard(() => (tabNow.value = v))) return;
      tabNow.value = v;
    },
  });
  const guardTab = (fn: (go: () => void) => boolean) => void (tabGuard = fn);
  const newRepoName = ref<string | null>(null);
  const swapKey = ref(0);

  watch(() => dlg.value?.kind, () => (fixErr.value = null));

  // ---------- errors with a command to run by hand ----------
  const hasFix = (e: CommandError) => !!(e.fix_command || e.path || e.kind === "remote_permission");
  /** The message of `e`; remembers it when it has a command or a path to show (see ErrLine). */
  function noteErr(e: unknown): string {
    const err = toCommandError(e);
    fixErr.value = hasFix(err) ? err : null;
    return err.message;
  }
  /** An error in the status pod; with a command or a path it gets a button that opens the details. */
  function failPod(id: string, title: LiveText, e: unknown) {
    const err = toCommandError(e);
    pod.result({
      id,
      wcPath: null,
      tone: "err",
      title,
      sub: err.message.split("\n")[0].slice(0, 120),
      buttons: hasFix(err) ? [{ label: () => t("查看命令"), kind: "link", run: () => (dlg.value = { kind: "remoteErr", title, err }) }] : undefined,
    });
  }

  // ---------- node / svnserve ----------
  const localState = computed<LocalState>(() => {
    if (!loaded.value) return "loading";
    if (tools.value && tools.value.missing.length) return "nf";
    if (starting.value) return "starting";
    const st = status.value?.state;
    if (st === "running") return "running";
    if (st === "port_in_use") return "busy";
    if (st === "external") return "external";
    if (!setupDone.value && repos.value.length === 0) return "setup";
    return "stopped";
  });
  const toolPath = (name: string) => tools.value?.tools.find((item) => item.name === name)?.found ?? null;
  const svnVersion = computed(() => toolPath("svnserve")?.version ?? toolPath("svnadmin")?.version ?? "");
  const canManageRepos = computed(() => (isRemote.value ? loaded.value && nodeConn.value === "ok" : !["loading", "nf", "setup"].includes(localState.value)));

  function resetNodeState() {
    tools.value = null;
    status.value = null;
    repos.value = [];
    curRepo.value = null;
    repoInfo.value = null;
    repoUrls.value = null;
    users.value = null;
    backups.value = [];
    backupsLoaded.value = false;
    hook.value = null;
    hookSelf.value = null;
    resetAcl();
    dlg.value = dlg.value && ["fingerprint", "nodeScan", "nodeForm"].includes(dlg.value.kind) ? dlg.value : null;
  }
  function setNodeId(id: string) {
    nodeId.value = id;
  }
  function setConn(id: string, state: NodeConn, error: CommandError | null = null) {
    conn.value = { ...conn.value, [id]: { state, error } };
  }

  // The backend names this computer in the current language: ask again when it changes.
  watch(getLang, async () => {
    if (loadError.value) await load();
    else if (nodes.value.length) nodes.value = await api.serverNodes().catch(() => nodes.value);
  });

  async function load(refreshTools = false) {
    loadError.value = null;
    let id = nodeId.value;
    // Another node may have been picked while this one was being read: its answers are dropped.
    const left = () => nodeId.value !== id;
    try {
      nodes.value = await api.serverNodes();
      if (!node.value) setNodeId(api.LOCAL_NODE);
      id = nodeId.value;
      if (node.value?.kind === "ssh") {
        await loadRemote(id, refreshTools);
      } else {
        const found = await api.serverTools(refreshTools);
        if (left()) return;
        tools.value = found;
        if (!found.missing.length) {
          const st = await api.serverStatus(id);
          const list = await api.repoAdminList(id);
          if (left()) return;
          status.value = st;
          repos.value = list;
        }
      }
    } catch (e) {
      if (!left()) loadError.value = toCommandError(e);
    } finally {
      if (!left()) loaded.value = true;
    }
  }
  /** Connect to the current remote node and read what the pages need; a failure marks it as down. */
  async function loadRemote(id: string, refreshTools = false) {
    setConn(id, "connecting");
    try {
      const [t, st, list] = await Promise.all([api.serverTools(refreshTools, id), api.serverStatus(id), api.repoAdminList(id)]);
      if (nodeId.value !== id) return;
      tools.value = t;
      status.value = st;
      repos.value = list;
      setConn(id, "ok");
    } catch (e) {
      if (nodeId.value !== id) return;
      status.value = null;
      repos.value = [];
      setConn(id, "down", toCommandError(e));
    }
  }
  /** Make `id` the current node (the route says which). */
  async function useNode(id: string) {
    if (id === nodeId.value && loaded.value) {
      void refreshRepos();
      return;
    }
    if (id !== nodeId.value) {
      setNodeId(id);
      resetNodeState();
    }
    loaded.value = false;
    await load();
  }
  async function refreshRepos() {
    const id = nid();
    try {
      repos.value = await api.repoAdminList(id);
      status.value = await api.serverStatus(id);
      if (isRemote.value && nodeId.value === id) setConn(id, "ok");
    } catch (e) {
      if (nodeId.value !== id) return;
      if (isRemote.value) setConn(id, "down", toCommandError(e));
      else loadError.value = toCommandError(e);
    }
  }

  function markSetup() {
    setupDone.value = true;
    localStorage.setItem(SETUP_KEY, "1");
  }

  async function start() {
    starting.value = true;
    try {
      status.value = await api.serverStart(nid());
      markSetup();
      swapKey.value++;
      const started = status.value;
      pod.result({
        id: "srv-start",
        wcPath: null,
        title: () => t("svnserve 已启动"),
        sub: () => t("{url}，端口 {port}", { url: started.lan_urls[0] ?? started.local_url, port: started.port }),
      });
    } catch (e) {
      status.value = (await api.serverStatus(nid()).catch(() => null)) ?? status.value;
      const err = toCommandError(e);
      if (err.kind !== "port_in_use" && err.kind !== "external_svnserve") pod.result({ id: "srv-start", wcPath: null, tone: "err", title: () => t("svnserve 没能启动"), sub: err.message });
      else swapKey.value++;
    } finally {
      starting.value = false;
    }
  }
  async function stop() {
    try {
      status.value = await api.serverStop(nid());
      swapKey.value++;
      pod.result({ id: "srv-stop", wcPath: null, title: () => t("svnserve 已停止"), sub: () => t("正在进行的检出和提交会断开") });
    } catch (e) {
      failPod("srv-stop", () => t("没能停止 svnserve"), e);
    }
  }
  /** Save root / port; restarts svnserve when it was running. */
  async function saveConf(patch: { root?: string; port?: number; listen?: "all" | "local"; tools_dir?: string }) {
    const wasRunning = status.value?.state === "running";
    // Save first: a refused value (a directory that does not exist) must not leave svnserve stopped.
    node.value = await api.serverNodeSet(nid(), patch);
    if (wasRunning) status.value = await api.serverStop(nid());
    // A new tool location changes what is installed as far as the pages are concerned.
    if (patch.tools_dir !== undefined) await load(true);
    if (tools.value && tools.value.missing.length) return;
    markSetup();
    await refreshRepos();
    if (wasRunning) await start();
  }
  async function useOtherPort(port: number) {
    node.value = await api.serverNodeSet(nid(), { port });
    await start();
  }

  // ---------- install (tools missing) ----------
  async function afterInstall() {
    await load(true);
    if (!tools.value?.missing.length) {
      const v = svnVersion.value;
      pod.result({ id: "srv-installed", wcPath: null, title: () => t("已安装 Subversion"), sub: () => t("找到 svnadmin 和 svnserve {version}", { version: v }) });
    }
  }

  // ---------- repositories ----------
  let lastFocusRefresh = 0;
  // 窗口重新获得焦点时静默刷新仓库列表和当前仓库概况；两次之间至少 3 秒
  async function refreshCurrent(force = false) {
    const now = Date.now();
    if (!force && now - lastFocusRefresh < 3000) return;
    lastFocusRefresh = now;
    await refreshRepos();
    const name = curRepo.value;
    if (!name) return;
    try {
      const info = await api.repoAdminInfo(nid(), name);
      if (curRepo.value === name) repoInfo.value = info;
    } catch {
      // 静默：保留旧数据
    }
  }
  const curRepo = ref<string | null>(null);
  const repoInfo = ref<AdminRepoInfo | null>(null);
  const repoUrls = ref<{ local: string; lan: string[] } | null>(null);

  async function openRepo(name: string) {
    curRepo.value = name;
    repoInfo.value = null;
    repoUrls.value = null;
    resetAcl();
    hook.value = null;
    hookSelf.value = null;
    backups.value = [];
    backupsLoaded.value = false;
    const [info, urls] = await Promise.all([api.repoAdminInfo(nid(), name), api.repoAdminUrl(nid(), name)]);
    if (curRepo.value !== name) return;
    repoInfo.value = info;
    repoUrls.value = urls;
  }
  async function createRepo(name: string, layout: boolean) {
    const r = await api.repoAdminCreate(nid(), name, layout);
    await refreshRepos();
    // Sections left over from an earlier repository of this name apply to the new one.
    const old = await api
      .authzGet(nid())
      .then((a) => a.parsed.sections.filter((x) => x.repo === r.name).reduce((n, x) => n + x.rules.length, 0))
      .catch(() => 0);
    newRepoName.value = r.name;
    window.setTimeout(() => (newRepoName.value = null), 1500);
    pod.result({
      id: "srv-repo-new",
      wcPath: null,
      title: () => t("已创建仓库 {name}", { name: r.name }),
      sub: old ? () => t("authz 里有同名仓库的旧规则，沿用了 {old} 条", { old }) : layout ? () => t("r1，已建好 trunk、branches、tags") : () => t("空仓库，还没有版本"),
      ttl: old ? 15_000 : 6000,
      buttons: [{ label: old ? () => t("查看权限") : () => t("添加用户"), kind: "secondary", run: () => { tab.value = "acl"; pod.clear("srv-repo-new"); } }],
    });
    return r;
  }
  async function deleteRepo(name: string, confirm: string, backupFirst: boolean) {
    let backupPath = "";
    if (isRemote.value) {
      // The server has no trash: the backup is made first by the core, then the repository is removed.
      const res = await api.repoAdminDelete(nid(), name, confirm, backupFirst);
      backupPath = res.backup?.path ?? "";
    } else {
      if (backupFirst) backupPath = (await api.backupCreate(nid(), name)).path;
      await api.repoAdminDelete(nid(), name, confirm, false);
    }
    await refreshRepos();
    const where = backupPath ? backupPath.replace(/[\\/][^\\/]*$/, "") : (node.value?.backup_dir ?? "");
    const remote = isRemote.value;
    pod.result({
      id: "srv-repo-del", wcPath: null, title: () => t("已删除仓库 {name}", { name }),
      sub: () => backupFirst ? t("删除前的备份在 {where}", { where }) : remote ? t("没有备份，服务器上已删除") : t("仓库目录在废纸篓里"),
      ttl: 5000,
    });
  }

  // ---------- users, groups ----------
  const users = ref<UsersOverview | null>(null);
  const selPerson = ref<string | null>(null);
  const peopleView = ref<"users" | "groups">("users");
  async function loadUsers() {
    users.value = await api.usersList(nid());
  }
  async function addUser(name: string, password: string | undefined, groups: string[]): Promise<CreatedCredential> {
    const cred = await api.usersAdd(nid(), name, password);
    for (const g of groups) {
      const grp = users.value?.groups.find((x) => x.name === g);
      if (grp) await api.usersGroupSetMembers(nid(), g, [...grp.members, name]);
    }
    await loadUsers();
    await loadAuthz();
    return cred;
  }
  async function resetPassword(name: string, password: string | undefined) {
    const cred = await api.usersResetPassword(nid(), name, password);
    await copyText(cred.password);
    pod.result({ id: "srv-reset", wcPath: null, title: () => t("已重置 {name} 的密码", { name }), sub: () => t("新密码已复制到剪贴板") });
    return cred;
  }
  async function removeUser(name: string) {
    await api.usersRemove(nid(), name);
    await Promise.all([loadUsers(), loadAuthz()]);
    if (selPerson.value === name) selPerson.value = null;
    pod.result({ id: "srv-user-del", wcPath: null, title: () => t("已删除用户 {name}", { name }), ttl: 6000 });
  }
  /** False: the group was made but its members could not be set (already reported in the pod). */
  async function addGroup(name: string, members: string[]): Promise<boolean> {
    await api.usersGroupAdd(nid(), name);
    if (members.length) {
      try {
        await api.usersGroupSetMembers(nid(), name, members);
      } catch (e) {
        await Promise.all([loadUsers(), loadAuthz()]).catch(() => {});
        failPod("srv-group-add", () => t("已新建组 @{name}，但没能添加成员", { name }), e);
        return false;
      }
    }
    await Promise.all([loadUsers(), loadAuthz()]);
    return true;
  }
  async function setMembers(group: string, members: string[]) {
    await api.usersGroupSetMembers(nid(), group, [...members]);
    await Promise.all([loadUsers(), loadAuthz()]);
  }
  async function removeGroup(name: string) {
    await api.usersGroupRemove(nid(), name);
    await Promise.all([loadUsers(), loadAuthz()]);
    if (selPerson.value === `@${name}`) selPerson.value = null;
  }
  const groupsOf = (user: string) => users.value?.users.find((u) => u.name === user)?.groups ?? [];

  // ---------- authz ----------
  const snapshot = ref<AuthzSnapshot | null>(null);
  /** The text the table is working on (the file, or the raw editor's text). */
  const workText = ref("");
  const workParsed = ref<AuthzParsed | null>(null);
  const extraPaths = ref<string[]>([]);
  const rawMode = ref(false);
  const rawParse = ref<AuthzParsed | null>(null);
  const backupsAuthz = ref<AuthzBackup[]>([]);
  const effective = ref<Record<string, Cell>>({});
  const freshPaths = ref<string[]>([]);
  const saving = ref<number | null>(null);
  const preview = ref<AuthzPreview | null>(null);
  const previewBusy = ref(false);
  const previewError = ref("");
  let parseSeq = 0;
  /** Where the table's changes go: `[repo:/path]` (default) or `[/path]`, which every repository reads. */
  const scope = ref<"repo" | "all">("repo");
  const scopeRepo = computed(() => (scope.value === "repo" ? curRepo.value : null));
  /** Accounts given a column of their own that no rule names yet. */
  const extraPrincipals = ref<string[]>([]);

  const dirty = computed(() => !!snapshot.value && workText.value !== snapshot.value.text);
  const rawErrors = computed(() => (rawMode.value ? (rawParse.value?.errors ?? []) : []));
  const dirtyCount = computed(() => {
    const a = cellMap(snapshot.value?.parsed ?? null);
    const b = cellMap(workParsed.value);
    let n = 0;
    for (const k of new Set([...a.keys(), ...b.keys()])) if (a.get(k) !== b.get(k)) n++;
    return n || (dirty.value ? 1 : 0);
  });

  /** Every rule of the file, keyed by repository ("" for all), path and principal. */
  function cellMap(p: AuthzParsed | null): Map<string, string> {
    const m = new Map<string, string>();
    for (const s of p?.sections ?? []) for (const r of s.rules) m.set(`${s.repo ?? ""}\u0000${s.path}\u0000${r.principal}`, r.access);
    return m;
  }
  function resetAcl() {
    snapshot.value = null;
    workText.value = "";
    workParsed.value = null;
    extraPaths.value = [];
    extraPrincipals.value = [];
    kindsSeq++;
    pathKinds.value = null;
    scope.value = "repo";
    rawMode.value = false;
    rawParse.value = null;
    freshPaths.value = [];
    preview.value = null;
    saving.value = null;
    selPerson.value = null;
    podDirty();
  }
  async function loadAuthz() {
    const keepWork = dirty.value ? workText.value : null;
    snapshot.value = await api.authzGet(nid());
    if (keepWork === null) {
      workText.value = snapshot.value.text;
      workParsed.value = snapshot.value.parsed;
    }
    backupsAuthz.value = await api.authzBackups(nid()).catch(() => []);
    podDirty();
  }
  async function setWorkText(text: string) {
    workText.value = text;
    const seq = ++parseSeq;
    const p = await api.authzParse(text);
    if (seq === parseSeq) {
      workParsed.value = p;
      if (rawMode.value) rawParse.value = p;
      podDirty();
    }
  }
  /** The section of the current scope at `path`. */
  const scopeSection = (path: string) => workParsed.value?.sections.find((s) => s.path === path && s.repo === scopeRepo.value);
  /** Set one cell: `access` null removes the principal's own rule in this scope (the rest then applies). */
  async function setCell(path: string, principal: string, access: "rw" | "r" | "" | null) {
    const sec = scopeSection(path);
    if (access === null && !sec?.rules.some((r) => r.principal === principal)) return;
    const rules: AuthzRule[] = (sec?.rules ?? []).filter((r) => r.principal !== principal).map((r) => ({ ...r }));
    if (access !== null) {
      const at = (sec?.rules ?? []).findIndex((r) => r.principal === principal);
      const next = { principal, access };
      if (at >= 0) rules.splice(Math.min(at, rules.length), 0, next);
      else rules.push(next);
    }
    const text = await api.authzApplyEdits(nid(), [{ repo: scopeRepo.value, path, rules: rules.length ? rules : null }], workText.value);
    await setWorkText(text);
    if (rules.length) extraPaths.value = extraPaths.value.filter((p) => p !== path);
    void loadEffective();
  }
  /** `[/path]` to `[repo:/path]` in the working text; saved through the usual review. */
  async function moveToRepo(path: string) {
    const repo = curRepo.value;
    if (!repo) return;
    const moved = await api.authzMoveToRepo(workText.value, repo, path);
    await setWorkText(moved.text);
    void loadEffective();
    if (moved.changed.length) {
      pod.result({
        id: "srv-acl-moved",
        wcPath: null,
        tone: "info",
        title: () => t("合并后 {n} 个账号在 {path} 的权限变了", { n: moved.changed.length, path }),
        sub: () => clauses(moved.changed.map((c) => t("{user}：{before}变{after}", { user: c.user, before: ACCESS_LABEL[c.before], after: ACCESS_LABEL[c.after] }))),
        ttl: 8000,
      });
    }
  }
  function addPrincipal(name: string) {
    if (!extraPrincipals.value.includes(name)) extraPrincipals.value.push(name);
  }
  function addPath(path: string) {
    if (!extraPaths.value.includes(path)) extraPaths.value.push(path);
    freshPaths.value = [path];
    window.setTimeout(() => (freshPaths.value = []), 1500);
  }
  function discard() {
    if (!snapshot.value) return;
    workText.value = snapshot.value.text;
    workParsed.value = snapshot.value.parsed;
    rawParse.value = null;
    extraPaths.value = [];
    rawMode.value = false;
    freshPaths.value = [];
    podDirty();
    void loadEffective();
    pod.result({ id: "srv-acl-discard", wcPath: null, title: () => t("已放弃权限改动"), sub: () => t("authz 没有变化"), ttl: 3000 });
  }
  async function setRaw(on: boolean) {
    if (on) {
      rawMode.value = true;
      rawParse.value = workParsed.value;
    } else {
      if (rawParse.value && rawParse.value.errors.length) return;
      rawMode.value = false;
      void loadEffective();
    }
  }

  /** Whether the current scope's view shows a section. */
  const visible = (s: { repo: string | null }) => s.repo === null || s.repo === scopeRepo.value;
  const paths = computed(() => {
    const set = new Set<string>(["/"]);
    for (const s of workParsed.value?.sections ?? []) if (visible(s)) set.add(s.path);
    for (const p of extraPaths.value) set.add(p);
    return sortPaths([...set]);
  });
  /**
   * What each listed path is in the current repository (`[/path]` rules are every repository's, the folder
   * may not be). Null until the first answer; empty when it could not be read, so no row is left out.
   */
  const pathKinds = ref<Record<string, AdminPathKind["kind"]> | null>(null);
  let kindsSeq = 0;
  async function loadPathKinds() {
    const repo = curRepo.value;
    if (!repo || !snapshot.value) return;
    const seq = ++kindsSeq;
    let found: Record<string, AdminPathKind["kind"]> = {};
    try {
      const list = await api.repoAdminPathKinds(nid(), repo, [...paths.value]);
      found = Object.fromEntries(list.map((x) => [x.path, x.kind]));
    } catch {
      // Not knowing is not the same as not there.
    }
    if (seq === kindsSeq && curRepo.value === repo) pathKinds.value = found;
  }
  watch([curRepo, snapshot, () => paths.value.join("\n")], () => void loadPathKinds());

  /** Groups, `*`, then everybody else a visible rule names (saved or working), plus the ones added by hand. */
  const columns = computed(() => {
    const base = [...(workParsed.value?.groups ?? []).map((g) => `@${g.name}`), "*"];
    const others = new Set<string>(extraPrincipals.value);
    for (const p of [snapshot.value?.parsed, workParsed.value])
      for (const s of p?.sections ?? []) if (visible(s)) for (const r of s.rules) if (!r.principal.startsWith("@")) others.add(r.principal);
    for (const x of base) others.delete(x);
    return [...base, ...[...others].sort((a, b) => a.localeCompare(b))];
  });
  /**
   * The cell of a path x principal, with inheritance from the nearest ancestor that names the principal.
   * At one path svn reads `[repo:/path]` before `[/path]`; a `*` rule there hides the whole global section.
   */
  function cellOf(path: string, principal: string, parsed: AuthzParsed | null = workParsed.value, repo: string | null = scopeRepo.value): Cell {
    const secs = parsed?.sections ?? [];
    for (let p: string | null = path; p; p = parentOf(p)) {
      const own = repo === null ? undefined : secs.find((s) => s.path === p && s.repo === repo);
      const mine = own?.rules.find((x) => x.principal === principal);
      if (mine) return { v: mine.access, inh: p !== path, from: p };
      if (own?.rules.some((x) => x.principal === "*")) continue;
      const r = secs.find((s) => s.path === p && s.repo === null)?.rules.find((x) => x.principal === principal);
      if (r) return { v: r.access, inh: p !== path, from: p, global: repo !== null };
    }
    return { v: "", inh: true, from: null };
  }
  /** Whether the current scope itself has a rule for the principal at the path. */
  const ownRule = (path: string, principal: string) => !!scopeSection(path)?.rules.some((r) => r.principal === principal);
  const originalCell = (path: string, principal: string) => cellOf(path, principal, snapshot.value?.parsed ?? null);
  const changedCell = (path: string, principal: string) => {
    const a = originalCell(path, principal);
    const b = cellOf(path, principal);
    return a.v !== b.v || a.inh !== b.inh || !!a.global !== !!b.global;
  };
  async function loadEffective() {
    const u = selPerson.value;
    if (!u || u.startsWith("@") || !curRepo.value) {
      effective.value = {};
      return;
    }
    const out: Record<string, Cell> = {};
    await Promise.all(
      paths.value.map(async (p) => {
        try {
          const e = await api.authzEffective(nid(), p, u, curRepo.value ?? undefined);
          out[p] = { v: e.access, inh: e.section !== p, from: e.section };
        } catch {
          out[p] = { v: "", inh: true, from: null };
        }
      }),
    );
    if (selPerson.value === u) effective.value = out;
  }
  function selectPerson(id: string | null) {
    selPerson.value = selPerson.value === id ? null : id;
    void loadEffective();
  }

  // ----- review / save / rollback -----
  async function openReview(rollback?: { id: string; time: number | null }) {
    preview.value = null;
    previewError.value = "";
    previewBusy.value = true;
    dlg.value = { kind: "review", rollback };
    try {
      const text = rollback ? await api.authzBackupText(nid(), rollback.id) : workText.value;
      reviewText.value = text;
      preview.value = await api.authzPreview(nid(), text, snapshot.value?.sha256);
    } catch (e) {
      previewError.value = noteErr(e);
    } finally {
      previewBusy.value = false;
    }
  }
  const reviewText = ref("");
  async function reloadForReview() {
    // Take the file as it is now and replay the user's cell changes on top of it.
    const before = snapshot.value?.parsed ?? null;
    const mine = workParsed.value;
    const fresh = await api.authzGet(nid());
    const edits: { repo: string | null; path: string; rules: AuthzRule[] | null }[] = [];
    const bm = cellMap(before);
    const mm = cellMap(mine);
    const touched = new Set<string>();
    for (const k of new Set([...bm.keys(), ...mm.keys()])) if (bm.get(k) !== mm.get(k)) touched.add(k.split("\u0000").slice(0, 2).join("\u0000"));
    snapshot.value = fresh;
    let text = fresh.text;
    for (const key of touched) {
      const [r, path] = key.split("\u0000");
      const repo = r || null;
      const rules = mine?.sections.find((s) => s.path === path && s.repo === repo)?.rules ?? [];
      edits.push({ repo, path, rules: rules.length ? plain(rules) : null });
    }
    if (edits.length) text = await api.authzApplyEdits(nid(), edits, fresh.text);
    await setWorkText(text);
    await openReview();
  }
  async function saveAuthz(rollback?: { id: string }) {
    saving.value = 0;
    const tick = window.setInterval(() => {
      if (saving.value !== null && saving.value < 3) saving.value++;
    }, 220);
    try {
      const text = rollback ? reviewText.value : workText.value;
      const res = rollback ? await api.authzRollback(nid(), rollback.id, snapshot.value?.sha256) : await api.authzSave(nid(), text, snapshot.value?.sha256);
      saving.value = 4;
      await new Promise((r) => window.setTimeout(r, 260));
      dlg.value = null;
      const backupId = res.backup ? res.backup.split(/[\\/]/).pop() : null;
      await loadAuthz();
      workText.value = snapshot.value?.text ?? "";
      workParsed.value = snapshot.value?.parsed ?? null;
      rawMode.value = false;
      void loadEffective();
      podDirty();
      pod.undo({
        id: "srv-acl-saved",
        wcPath: null,
        title: rollback ? () => t("已回滚权限") : () => t("已保存权限"),
        sub: rollback ? () => t("回滚前的文件也备份了") : () => t("旧文件已备份"),
        seconds: 6,
        onUndo: () => void (backupId ? undoSave(backupId) : undefined),
        onView: () => void openBackups(true),
        viewLabel: () => t("查看备份"),
      });
    } catch (e) {
      saving.value = null;
      const err = toCommandError(e);
      if (err.kind === "authz_changed") await openReview();
      else previewError.value = noteErr(err);
    } finally {
      window.clearInterval(tick);
      saving.value = null;
    }
  }
  async function undoSave(backupId: string) {
    try {
      await api.authzRollback(nid(), backupId, undefined);
      await loadAuthz();
      workText.value = snapshot.value?.text ?? "";
      workParsed.value = snapshot.value?.parsed ?? null;
      pod.result({ id: "srv-acl-undo", wcPath: null, title: () => t("已撤销保存"), sub: () => t("权限回到保存前的样子") });
    } catch (e) {
      failPod("srv-acl-undo", () => t("没能撤销"), e);
    }
  }
  /** Refreshes the authz backup list; with `show` it also opens the history menu. */
  async function openBackups(show = false) {
    backupsAuthz.value = await api.authzBackups(nid()).catch(() => []);
    if (show) (document.querySelector("[data-acl-baks]") as HTMLElement | null)?.click();
  }

  // ----- protect branch -----
  const protectPreview = ref<Awaited<ReturnType<typeof api.authzProtectPreview>> | null>(null);
  const protectBusy = ref(false);
  async function runProtect(p: { target: string; adminGroup: string; writable?: string[]; restrictedGroups?: string[] }) {
    protectBusy.value = true;
    try {
      protectPreview.value = await api.authzProtectPreview(nid(), plain({ repo: curRepo.value, ...p, baseText: workText.value, baseSha256: snapshot.value?.sha256 }));
    } finally {
      protectBusy.value = false;
    }
  }
  async function applyProtect() {
    const text = protectPreview.value?.text;
    if (!text) return;
    const before = new Set(workParsed.value?.sections.map((s) => s.path) ?? []);
    await setWorkText(text);
    freshPaths.value = (workParsed.value?.sections ?? []).map((s) => s.path).filter((p) => !before.has(p) || p.startsWith("/trunk"));
    window.setTimeout(() => (freshPaths.value = []), 1500);
    rawMode.value = false;
    dlg.value = null;
    void loadEffective();
  }

  // ---------- pod: unsaved permission changes ----------
  function podDirty() {
    const bad = rawMode.value && (rawParse.value?.errors.length ?? 0) > 0;
    if (!dirty.value || !snapshot.value) {
      pod.clear("srv-acl-dirty");
      return;
    }
    pod.check({
      id: "srv-acl-dirty",
      wcPath: null,
      tone: "warn",
      title: bad ? () => t("authz 原文有错误") : () => t("权限有 {value} 处改动还没保存", { value: dirtyCount.value }),
      sub: () => t("保存前会预览差异"),
      buttons: [
        { label: () => t("放弃"), kind: "secondary", run: () => discard() },
        { label: () => t("检查并保存"), kind: "primary", run: () => void openReview(), disabled: bad },
      ],
    });
  }

  // ---------- hook ----------
  const hook = ref<HookStatus | null>(null);
  const hookPv = ref<HookPreview | null>(null);
  const hookSelf = ref<HookSelftest | null>(null);
  const hookBusy = ref<"" | "install" | "selftest" | "uninstall" | "preview">("");
  const hookStep = ref<number | null>(null);
  const hookError = ref("");
  const hookCfg = ref<HookConfig>({ admins: [], protected: ["/trunk"], message: "" });
  /** Counts uninstalls of the merge check. */
  const guardRemoved = ref(0);
  async function loadHook() {
    if (!curRepo.value) return;
    const node = nid();
    const repo = curRepo.value;
    const next = await api.hookStatus(node, repo);
    // Another repository was opened meanwhile: this answer is not about it.
    if (node !== nid() || repo !== curRepo.value) return;
    hook.value = next;
    if (hook.value.config) hookCfg.value = plain(hook.value.config);
    else if (!hookCfg.value.admins.length) {
      const adm = users.value?.groups.find((g) => g.name === "admins");
      hookCfg.value = { admins: [...(adm?.members ?? [])], protected: ["/trunk"],
      // Prefilled in the language of the moment; what gets saved stays as written.
      message: t("只有管理员可以把分支合并到 /trunk。请把要合并的分支和版本发给管理员。") };
    }
    await loadHookPreview();
  }
  async function loadHookPreview() {
    if (!curRepo.value) return;
    try {
      hookPv.value = await api.hookPreview(nid(), curRepo.value, plain(hookCfg.value));
    } catch {
      hookPv.value = null;
    }
  }
  async function installHook() {
    if (!curRepo.value) return;
    hookBusy.value = "install";
    hookError.value = "";
    hookStep.value = 0;
    const tick = window.setInterval(() => {
      if (hookStep.value !== null && hookStep.value < 2) hookStep.value++;
    }, 400);
    try {
      hook.value = await api.hookInstall(nid(), curRepo.value, plain(hookCfg.value));
      window.clearInterval(tick);
      hookStep.value = 3;
      const item = await api.hookSelftest(nid(), curRepo.value);
      hookSelf.value = item;
      hookStep.value = 4;
      await new Promise((r) => window.setTimeout(r, 300));
      dlg.value = null;
      hookResultPod(item);
    } catch (e) {
      hookError.value = noteErr(e);
    } finally {
      window.clearInterval(tick);
      hookStep.value = null;
      hookBusy.value = "";
    }
  }
  function hookResultPod(item: HookSelftest) {
    if (item.ok) pod.result({ id: "srv-hook", wcPath: null, title: () => t("钩子已安装，自检通过"), sub: () => t("普通账号合并到 /trunk 会被拒绝"), ttl: 5000 });
    else pod.result({ id: "srv-hook", wcPath: null, tone: "err", title: () => t("钩子装好了，但自检没通过"), sub: () => t("现在所有提交都会被拒绝"), buttons: [{ label: () => t("关闭"), kind: "secondary", run: () => pod.clear("srv-hook") }] });
  }
  async function selftest() {
    if (!curRepo.value) return;
    hookBusy.value = "selftest";
    const id = pod.task({ id: "srv-hook-t", wcPath: null, title: () => t("正在自检"), sub: () => t("3 个测试事务") });
    try {
      hookSelf.value = await api.hookSelftest(nid(), curRepo.value);
      pod.clear(id);
      if (hookSelf.value.ok) pod.result({ id: "srv-hook-t2", wcPath: null, title: () => t("自检通过"), sub: () => t("3 个测试事务的结果都符合预期"), ttl: 4000 });
      else hookResultPod(hookSelf.value);
    } catch (e) {
      pod.clear(id);
      failPod("srv-hook-t2", () => t("自检没能运行"), e);
    } finally {
      hookBusy.value = "";
    }
  }
  async function saveHookConfig() {
    if (!curRepo.value) return;
    hookBusy.value = "install";
    try {
      hook.value = await api.hookInstall(nid(), curRepo.value, plain(hookCfg.value));
      await selftest();
    } catch (e) {
      failPod("srv-hook", () => t("没能保存配置"), e);
    } finally {
      hookBusy.value = "";
    }
  }
  async function fixHookPermissions() {
    if (!curRepo.value) return;
    hookBusy.value = "install";
    try {
      const fixed = hook.value?.permission_issues ?? [];
      hook.value = await api.hookFixPermissions(nid(), curRepo.value);
      hookSelf.value = await api.hookSelftest(nid(), curRepo.value);
      pod.result(
        hookSelf.value.ok
          ? { id: "srv-hook", wcPath: null, title: () => t("已修正配置文件权限，自检通过"), sub: () => t("{files} 的权限已修正（脚本 755，配置 644）", { files: listText(fixed) }), ttl: 5000 }
          : { id: "srv-hook", wcPath: null, tone: "err", title: () => t("权限已修正，但自检还没通过"), sub: () => t("看左边的自检结果") },
      );
    } catch (e) {
      failPod("srv-hook", () => t("没能修正权限"), e);
    } finally {
      hookBusy.value = "";
    }
  }
  async function uninstallHook() {
    if (!curRepo.value) return;
    hookBusy.value = "uninstall";
    try {
      hook.value = await api.hookUninstall(nid(), curRepo.value);
      guardRemoved.value++;
      hookSelf.value = null;
      dlg.value = null;
      pod.result({ id: "srv-hook", wcPath: null, title: () => t("已卸载钩子"), sub: () => t("pre-commit 恢复成安装前的样子"), ttl: 4000 });
      await loadHookPreview();
    } catch (e) {
      hookError.value = noteErr(e);
    } finally {
      hookBusy.value = "";
    }
  }

  // ---------- backups ----------
  const backups = ref<BackupEntry[]>([]);
  /** False until the first list of the current repository has come back (the page shows skeleton rows meanwhile). */
  const backupsLoaded = ref(false);
  const bakRunning = ref<BackupProgress | "start" | null>(null);
  const freshBackup = ref<string | null>(null);
  async function loadBackups() {
    if (!curRepo.value) return;
    try {
      backups.value = (await api.backupList(nid(), curRepo.value)).sort((a, b) => (b.time ?? 0) - (a.time ?? 0));
    } finally {
      backupsLoaded.value = true;
    }
  }
  async function backupNow() {
    const repo = curRepo.value;
    if (!repo) return;
    bakRunning.value = "start";
    pod.task({ id: "srv-bak", wcPath: null, title: () => t("正在备份 {repo}", { repo }), sub: "svnadmin hotcopy" });
    const off = await api.onBackupProgress((p) => {
      if (p.repo !== repo) return;
      bakRunning.value = p;
      pod.progress("srv-bak", null, p.line ? () => t("svnadmin hotcopy，{line}", { line: p.line }) : "svnadmin hotcopy");
    });
    try {
      const e = await api.backupCreate(nid(), repo);
      await loadBackups();
      freshBackup.value = e.id;
      window.setTimeout(() => (freshBackup.value = null), 1500);
      pod.clear("srv-bak");
      pod.result({ id: "srv-bak-done", wcPath: null, title: () => t("已备份 {repo}", { repo }), sub: `${e.revision != null ? t("r{revision}，", { revision: e.revision }) : ""}${formatBytes(e.size_bytes)}`, ttl: 4000 });
    } catch (e) {
      const err = toCommandError(e);
      await loadBackups().catch(() => undefined);
      pod.clear("srv-bak");
      const failed = backups.value.find((b) => !b.ok);
      pod.result({
        id: "srv-bak-fail",
        wcPath: null,
        tone: "err",
        title: () => t("备份失败：{error}", { error: err.message.split("\n")[0].slice(0, 40) }),
        sub: () => t("仓库没有变化"),
        buttons: [
          { label: () => t("查看原因"), kind: "link", run: () => (dlg.value = { kind: "bakWhy", entry: failed ?? ({ repo, id: "", path: "", time: null, size_bytes: 0, revision: null, how: "manual", ok: false, error: err.message } as BackupEntry) }) },
          { label: () => t("重试"), kind: "secondary", run: () => { pod.clear("srv-bak-fail"); void backupNow(); } },
        ],
      });
    } finally {
      off();
      bakRunning.value = null;
    }
  }
  async function restoreBackup(entry: BackupEntry, confirm: string) {
    const id = pod.task({ id: "srv-restore", wcPath: null, title: () => t("正在恢复 {repo}", { repo: entry.repo }), sub: isRemote.value ? () => t("现在的仓库会存进备份目录") : () => t("先备份现在的仓库") });
    dlg.value = null;
    try {
      const r = await api.backupRestore(nid(), entry.repo, entry.id, confirm);
      pod.clear(id);
      await Promise.all([loadBackups(), openRepo(entry.repo), refreshRepos()]);
      pod.result({ id: "srv-restored", wcPath: null, title: () => t("已恢复到 r{revision_after}", { revision_after: r.revision_after ?? entry.revision ?? "?" }), sub: () => t("恢复前的仓库已存为一份备份"), ttl: 6000 });
    } catch (e) {
      pod.clear(id);
      failPod("srv-restored", () => t("恢复没有完成"), e);
    }
  }
  async function deleteBackup(entry: BackupEntry) {
    await api.backupDelete(nid(), entry.repo, entry.id);
    await loadBackups();
  }
  async function setSchedule(s: { enabled?: boolean; time?: string; keep?: number; weekdays?: number[] }) {
    node.value = await api.serverNodeSet(nid(), { schedule: s });
  }
  async function setBackupDir(dir: string) {
    node.value = await api.serverNodeSet(nid(), { backup_dir: dir });
    await loadBackups();
  }
  let offSched: (() => void) | null = null;
  async function listenSchedule() {
    if (offSched) return;
    offSched = await api.onScheduledBackup((r) => {
      pod.result(
        r.ok
          ? { id: `srv-sched-${r.repo}`, wcPath: null, title: () => t("定时备份完成：{repo}", { repo: r.repo }), ttl: 4000 }
          : { id: `srv-sched-${r.repo}`, wcPath: null, tone: "err", title: () => t("定时备份失败：{repo}", { repo: r.repo }), sub: r.error ?? undefined },
      );
      if (curRepo.value === r.repo) void loadBackups();
    });
  }

  // ---------- remote nodes: add, connection settings, host key ----------
  /** The four steps of a connection check, shown one row at a time. `revealed` rows are final; the next one spins while `busy`. */
  const scan = ref<{ steps: SshProbeStep[]; revealed: number; busy: boolean; error: string; draft: SshNodeDraft | null; edit: string | null; root: string }>({
    steps: [],
    revealed: 0,
    busy: false,
    error: "",
    draft: null,
    edit: null,
    root: "",
  });
  /** What the form shows when it opens again (after a failed check, "返回修改"). */
  const formSeed = ref<{ draft: SshNodeDraft; edit: string | null } | null>(null);
  let retry: (() => Promise<string | null>) | null = null;
  let scanToken = 0;
  const pause = (ms: number) => new Promise((r) => window.setTimeout(r, document.documentElement.classList.contains("rm") ? 0 : ms));

  async function reveal(steps: SshProbeStep[]) {
    scan.value.steps = steps;
    for (let i = 0; i < steps.length; i++) {
      scan.value.revealed = i;
      await pause(170);
    }
    scan.value.revealed = steps.length;
    scan.value.busy = false;
  }
  const hostKeyStep = (steps: SshProbeStep[]) => steps.find((x) => !x.ok && (x.kind === "ssh_host_unknown" || x.kind === "ssh_host_changed"));
  function openScan(draft: SshNodeDraft, edit: string | null) {
    scanToken++;
    formSeed.value = { draft: plain(draft), edit };
    scan.value = { steps: [], revealed: 0, busy: true, error: "", draft: plain(draft), edit, root: "" };
    dlg.value = { kind: "nodeScan" };
  }
  function askFingerprint(draft: SshNodeDraft | null, host: string, sshPort: number, fp: SshFingerprint | undefined, old: SshFingerprint | null | undefined, flow: boolean) {
    if (!fp) {
      scan.value.busy = false;
      scan.value.error = t("服务器没有给出主机指纹");
      return;
    }
    dlg.value = { kind: "fingerprint", host, sshPort, fp: plain(fp), old: old ? plain(old) : null, flow };
    void draft;
  }

  /** Check a new node and save it when all four steps pass. Resolves to the new node's id, or null. */
  async function addNode(draft: SshNodeDraft): Promise<string | null> {
    openScan(draft, null);
    retry = () => addNode(draft);
    const token = scanToken;
    let res;
    try {
      res = await api.serverNodeAdd(plain(draft));
    } catch (e) {
      scan.value.busy = false;
      scan.value.error = noteErr(e);
      return null;
    }
    if (token !== scanToken) {
      // Cancelled while the check was running: a node that got saved anyway is taken back.
      if (res.saved && res.node) await api.serverNodeRemove(res.node.id).catch(() => undefined);
      return null;
    }
    const bad = hostKeyStep(res.probe.steps);
    if (bad) {
      askFingerprint(draft, draft.host, draft.sshPort ?? 22, res.probe.fingerprint, res.probe.old_fingerprint, true);
      return null;
    }
    scan.value.root = res.probe.root_found ?? "";
    await reveal(res.probe.steps);
    if (!res.saved || !res.node) return null;
    await pause(280);
    clearScan();
    nodes.value = await api.serverNodes();
    setNodeId(res.node.id);
    resetNodeState();
    dlg.value = null;
    loaded.value = false;
    await load();
    const addedName = res.node.name;
    const repoCount = repos.value.length;
    pod.result({ id: "srv-node-added", wcPath: null, title: () => t("已添加{name}", { name: addedName }), sub: () => t("找到 {n} 个仓库", { n: repoCount }), ttl: 4000 });
    return res.node.id;
  }

  /** Save new connection settings of a remote node and check them. Empty `secret` keeps the stored one. */
  async function editNode(id: string, draft: SshNodeDraft): Promise<boolean> {
    openScan(draft, id);
    retry = async () => ((await editNode(id, draft)) ? id : null);
    try {
      await api.serverNodeSet(
        id,
        { name: draft.name, host: draft.host, ssh_port: draft.sshPort ?? 22, user: draft.user, auth: draft.auth ?? "key", key_path: draft.keyPath ?? "", root: draft.root || undefined },
        draft.secret ? draft.secret : undefined,
      );
      nodes.value = await api.serverNodes();
    } catch (e) {
      scan.value.busy = false;
      scan.value.error = noteErr(e);
      return false;
    }
    let probe;
    try {
      probe = await api.serverNodeProbe({ node: id });
    } catch (e) {
      scan.value.busy = false;
      scan.value.error = noteErr(e);
      return false;
    }
    if (hostKeyStep(probe.steps)) {
      askFingerprint(draft, draft.host, draft.sshPort ?? 22, probe.fingerprint, probe.old_fingerprint, true);
      return false;
    }
    scan.value.root = probe.root_found ?? "";
    await reveal(probe.steps);
    const ok = probe.steps.length === 4 && probe.steps.every((x) => x.ok);
    if (!ok) {
      setConn(id, "down", null);
      return false;
    }
    await pause(280);
    clearScan();
    dlg.value = null;
    if (id === nodeId.value) {
      loaded.value = false;
      await load();
    }
    pod.result({ id: "srv-node-saved", wcPath: null, title: () => t("已保存连接设置"), sub: `${draft.user}@${draft.host}`, ttl: 4000 });
    return true;
  }
  /** The secrets typed in the form do not stay in memory once the node is saved. */
  function clearScan() {
    formSeed.value = null;
    retry = null;
    window.setTimeout(() => {
      if (dlg.value?.kind !== "nodeScan") scan.value.draft = null;
    }, 500);
  }
  function cancelScan() {
    scanToken++;
    scan.value.busy = false;
    retry = null;
    formSeed.value = null;
    if (dlg.value?.kind === "nodeScan") dlg.value = null;
  }
  /** "返回修改" on a failed check. */
  function backToForm() {
    dlg.value = { kind: "nodeForm", edit: formSeed.value?.edit ?? undefined };
  }
  async function retryScan() {
    await retry?.();
  }

  async function trustHostKey(): Promise<string | null> {
    const d = dlg.value;
    if (!d || d.kind !== "fingerprint") return null;
    await api.serverNodeTrust(d.host, d.sshPort, d.fp);
    if (d.flow && retry) return retry();
    dlg.value = null;
    loaded.value = false;
    await load();
    return nodeId.value;
  }
  /** "断开": the host key is not accepted; the node stays disconnected. */
  function refuseHostKey() {
    const d = dlg.value;
    dlg.value = null;
    if (!d || d.kind !== "fingerprint" || d.flow) return;
    setConn(nodeId.value, "down", {
      kind: d.old ? "ssh_host_changed" : "ssh_host_unknown",
      code: null,
      message: d.old ? t("{host} 的主机指纹和记下的不一样，没有信任，已断开。", { host: d.host }) : t("没有信任 {host} 的主机指纹，没有连接。", { host: d.host }),
      fingerprint: d.fp,
      old_fingerprint: d.old ?? null,
    });
    status.value = null;
    repos.value = [];
  }
  onHostKeyProblem((id, err) => {
    const target = id ?? nodeId.value;
    const n = nodes.value.find((x) => x.id === target);
    if (!n || n.kind !== "ssh") return;
    if (target !== nodeId.value) return;
    if (dlg.value?.kind === "fingerprint" || dlg.value?.kind === "nodeScan") return;
    if (!err.fingerprint) return;
    dlg.value = { kind: "fingerprint", host: n.host ?? "", sshPort: n.ssh_port ?? 22, fp: plain(err.fingerprint), old: err.old_fingerprint ? plain(err.old_fingerprint) : null, flow: false };
  });

  async function reconnect() {
    const id = nodeId.value;
    setConn(id, "connecting");
    loaded.value = false;
    await load(true);
    if (nodeId.value === id && connOf(id) === "ok") {
      const name = node.value?.name ?? "";
      const host = node.value?.host ?? "";
      const repoCount = repos.value.length;
      pod.result({ id: "srv-node-recon", wcPath: null, title: () => t("已连接{name}", { name }), sub: () => t("{host}，{n} 个仓库", { host, n: repoCount }), ttl: 4000 });
    }
  }
  async function renameNode(name: string) {
    node.value = await api.serverNodeSet(nid(), { name });
  }
  async function removeNode(): Promise<void> {
    const n = node.value;
    if (!n || n.kind !== "ssh") return;
    await api.serverNodeRemove(n.id);
    nodes.value = await api.serverNodes();
    const { [n.id]: _gone, ...rest } = conn.value;
    conn.value = rest;
    pod.result({ id: "srv-node-removed", wcPath: null, title: () => t("已从 OpenSvn 里移除{name}", { name: n.name }), sub: () => t("服务器不受影响"), ttl: 4000 });
  }

  // ---------- connect a client with a repository account ----------
  async function connectClient(o: { url: string; dest: string; user: string; password: string }, router: Router) {
    const ui = useUiStore();
    const ws = useWorkspaceStore();
    const c = ui.checkout;
    Object.assign(c, { url: o.url, dest: o.dest, phase: "running", error: "", filesDone: 0, currentFile: "" });
    dlg.value = null;
    await router.push("/workspace");
    const off = await onSvnProgress((p) => {
      if (p.op !== "checkout") return;
      c.filesDone = p.files_done ?? c.filesDone + 1;
      const m = p.line.match(/^[A-Z ]{1,5}\s+(.+)$/);
      c.currentFile = m ? m[1] : p.line;
    });
    try {
      await svnCheckout(o.url, o.dest, null, { username: o.user, password: o.password, remember: true });
      c.phase = "form";
      await ws.load();
      ws.select(o.dest);
      pod.result({ id: "srv-checkout-ok", wcPath: null, title: () => t("检出完成"), sub: () => t("{user} 的账号已交给 svn 保存", { user: o.user }) });
    } catch (e) {
      const err = toCommandError(e);
      c.phase = "form";
      if (err.kind === "cancelled") pod.result({ id: "checkout-cancelled", wcPath: null, title: () => t("已取消检出"), sub: () => t("已下载的文件已删除") });
      else
        pod.result({
          id: "srv-checkout-fail",
          wcPath: null,
          tone: "err",
          title: err.kind === "auth_required" ? () => t("{user} 的用户名或密码不对", { user: o.user }) : err.kind === "authz_denied" ? () => t("{user} 没有读取这个地址的权限", { user: o.user }) : () => t("检出失败"),
          sub: err.message.split("\n")[0].slice(0, 120),
        });
    } finally {
      off();
    }
  }

  return {
    guardTab, nodes, nodeId, node, isRemote, conn, connOf, nodeConn, connError, fixErr, useNode, setConn, noteErr, failPod, hasFix,
    scan, formSeed, addNode, editNode, cancelScan, backToForm, retryScan, trustHostKey, refuseHostKey, reconnect, renameNode, removeNode, resetNodeState,
    tools, status, repos, loaded, loadError, starting, setupDone, dlg, tab, newRepoName, swapKey,
    localState, toolPath, svnVersion, canManageRepos,
    load, refreshRepos, refreshCurrent, markSetup, start, stop, saveConf, useOtherPort, afterInstall,
    curRepo, repoInfo, repoUrls, openRepo, createRepo, deleteRepo,
    users, selPerson, peopleView, loadUsers, addUser, resetPassword, removeUser, addGroup, setMembers, removeGroup, groupsOf,
    snapshot, workText, workParsed, extraPaths, rawMode, rawParse, rawErrors, backupsAuthz, effective, freshPaths, saving, preview, previewBusy, previewError, reviewText,
    scope, scopeRepo, ownRule, moveToRepo, addPrincipal, dirty, dirtyCount, paths, pathKinds, columns, loadAuthz, setWorkText, setCell, addPath, discard, setRaw, cellOf, changedCell, originalCell, loadEffective, selectPerson,
    openReview, reloadForReview, saveAuthz, openBackups, protectPreview, protectBusy, runProtect, applyProtect, podDirty,
    hook, hookPv, hookSelf, hookBusy, hookStep, hookError, hookCfg, loadHook, loadHookPreview, installHook, guardRemoved, selftest, saveHookConfig, fixHookPermissions, uninstallHook,
    backups, backupsLoaded, bakRunning, freshBackup, loadBackups, backupNow, restoreBackup, deleteBackup, setSchedule, setBackupDir, listenSchedule,
    connectClient,
  };
});

export { accessRank };
