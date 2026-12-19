import { defineStore } from "pinia";
import { computed, ref } from "vue";
import type { Router } from "vue-router";
import * as api from "../api/server";
import { onSvnProgress, svnCheckout, toCommandError } from "../api/svn";
import type {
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
  ServerStatus,
  ServerToolsReport,
  UsersOverview,
} from "../api/types";
import { copyText } from "../utils/clipboard";
import { formatBytes } from "../utils/format";
import { usePodStore } from "./pod";
import { useUiStore } from "./ui";
import { useWorkspaceStore } from "./workspace";

const NODE = api.LOCAL_NODE;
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
  | { kind: "groupAdd" }
  | { kind: "connect"; user: string; password?: string }
  | { kind: "review"; rollback?: { id: string; time: number | null } }
  | { kind: "protect" }
  | { kind: "addPath" }
  | { kind: "hookInstall" }
  | { kind: "hookUninstall" }
  | { kind: "restore"; entry: BackupEntry }
  | { kind: "bakWhy"; entry: BackupEntry }
  | { kind: "bakDelete"; entry: BackupEntry };

const accessRank = { "": 0, r: 1, rw: 2 } as const;
export const ACCESS_LABEL: Record<string, string> = { rw: "读写", r: "只读", "": "无权限" };

export interface Cell {
  /** The value that applies (own rule, or the nearest ancestor's). */
  v: "rw" | "r" | "";
  /** True when this path has no rule of its own for the principal. */
  inh: boolean;
  from: string | null;
}

export const parentOf = (p: string): string | null => (p === "/" ? null : p.lastIndexOf("/") === 0 ? "/" : p.slice(0, p.lastIndexOf("/")));
export const sortPaths = (ps: string[]) => [...ps].sort((a, b) => (a === "/" ? -1 : b === "/" ? 1 : a.localeCompare(b)));

export function useServerErrorText(e: unknown): string {
  return toCommandError(e).message;
}

export const useServerStore = defineStore("server", () => {
  const pod = usePodStore();
  const node = ref<ServerNode | null>(null);
  const tools = ref<ServerToolsReport | null>(null);
  const status = ref<ServerStatus | null>(null);
  const repos = ref<AdminRepo[]>([]);
  const loaded = ref(false);
  const loadError = ref<CommandError | null>(null);
  const starting = ref(false);
  const setupDone = ref(localStorage.getItem(SETUP_KEY) === "1");
  /** Seconds svnserve has been up, ticking from the last status read. */
  const dlg = ref<SrvDialog | null>(null);
  const tab = ref<RepoTab>("info");
  const newRepoName = ref<string | null>(null);
  const swapKey = ref(0);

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
  const toolPath = (name: string) => tools.value?.tools.find((t) => t.name === name)?.found ?? null;
  const svnVersion = computed(() => toolPath("svnserve")?.version ?? toolPath("svnadmin")?.version ?? "");
  const canManageRepos = computed(() => !["loading", "nf", "setup"].includes(localState.value));

  async function load(refreshTools = false) {
    loadError.value = null;
    try {
      node.value = await api.serverNodes().then((l) => l[0] ?? null);
      tools.value = await api.serverTools(refreshTools);
      if (!tools.value.missing.length) {
        status.value = await api.serverStatus(NODE);
        repos.value = await api.repoAdminList(NODE);
      }
    } catch (e) {
      loadError.value = toCommandError(e);
    } finally {
      loaded.value = true;
    }
  }
  async function refreshRepos() {
    try {
      repos.value = await api.repoAdminList(NODE);
      status.value = await api.serverStatus(NODE);
    } catch (e) {
      loadError.value = toCommandError(e);
    }
  }

  function markSetup() {
    setupDone.value = true;
    localStorage.setItem(SETUP_KEY, "1");
  }

  async function start() {
    starting.value = true;
    try {
      status.value = await api.serverStart(NODE);
      markSetup();
      swapKey.value++;
      pod.result({
        id: "srv-start",
        wcPath: null,
        title: "svnserve 已启动",
        sub: `${status.value.lan_urls[0] ?? status.value.local_url}，端口 ${status.value.port}`,
      });
    } catch (e) {
      status.value = (await api.serverStatus(NODE).catch(() => null)) ?? status.value;
      const err = toCommandError(e);
      if (err.kind !== "port_in_use" && err.kind !== "external_svnserve") pod.result({ id: "srv-start", wcPath: null, tone: "err", title: "svnserve 没能启动", sub: err.message });
      else swapKey.value++;
    } finally {
      starting.value = false;
    }
  }
  async function stop() {
    try {
      status.value = await api.serverStop(NODE);
      swapKey.value++;
      pod.result({ id: "srv-stop", wcPath: null, title: "svnserve 已停止", sub: "正在进行的检出和提交会断开" });
    } catch (e) {
      pod.result({ id: "srv-stop", wcPath: null, tone: "err", title: "没能停止 svnserve", sub: toCommandError(e).message });
    }
  }
  /** Save root / port; restarts svnserve when it was running. */
  async function saveConf(patch: { root?: string; port?: number; listen?: "all" | "local"; tools_dir?: string }) {
    const wasRunning = status.value?.state === "running";
    // Save first: a refused value (a directory that does not exist) must not leave svnserve stopped.
    node.value = await api.serverNodeSet(NODE, patch);
    if (wasRunning) status.value = await api.serverStop(NODE);
    // A new tool location changes what is installed as far as the pages are concerned.
    if (patch.tools_dir !== undefined) await load(true);
    if (tools.value && tools.value.missing.length) return;
    markSetup();
    await refreshRepos();
    if (wasRunning) await start();
  }
  async function useOtherPort(port: number) {
    node.value = await api.serverNodeSet(NODE, { port });
    await start();
  }

  // ---------- install (tools missing) ----------
  async function afterInstall() {
    await load(true);
    if (!tools.value?.missing.length) {
      const v = svnVersion.value;
      pod.result({ id: "srv-installed", wcPath: null, title: "已安装 Subversion", sub: `找到 svnadmin 和 svnserve ${v}` });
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
      const info = await api.repoAdminInfo(NODE, name);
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
    const [info, urls] = await Promise.all([api.repoAdminInfo(NODE, name), api.repoAdminUrl(NODE, name)]);
    if (curRepo.value !== name) return;
    repoInfo.value = info;
    repoUrls.value = urls;
  }
  async function createRepo(name: string, layout: boolean) {
    const r = await api.repoAdminCreate(NODE, name, layout);
    await refreshRepos();
    newRepoName.value = r.name;
    window.setTimeout(() => (newRepoName.value = null), 1500);
    pod.result({
      id: "srv-repo-new",
      wcPath: null,
      title: `已创建仓库 ${r.name}`,
      sub: layout ? "r1，已建好 trunk、branches、tags" : "空仓库，还没有版本",
      ttl: 6000,
      buttons: [{ label: "添加用户", kind: "secondary", run: () => { tab.value = "acl"; pod.clear("srv-repo-new"); } }],
    });
    return r;
  }
  async function deleteRepo(name: string, confirm: string, backupFirst: boolean) {
    if (backupFirst) await api.backupCreate(NODE, name);
    await api.repoAdminDelete(NODE, name, confirm);
    await refreshRepos();
    pod.result({ id: "srv-repo-del", wcPath: null, title: `已删除仓库 ${name}`, sub: backupFirst ? `删除前的备份在 ${node.value?.backup_dir ?? ""}` : "仓库目录在废纸篓里", ttl: 5000 });
  }

  // ---------- users, groups ----------
  const users = ref<UsersOverview | null>(null);
  const selPerson = ref<string | null>(null);
  const peopleView = ref<"users" | "groups">("users");
  async function loadUsers() {
    users.value = await api.usersList(NODE);
  }
  async function addUser(name: string, password: string | undefined, groups: string[]): Promise<CreatedCredential> {
    const cred = await api.usersAdd(NODE, name, password);
    for (const g of groups) {
      const grp = users.value?.groups.find((x) => x.name === g);
      if (grp) await api.usersGroupSetMembers(NODE, g, [...grp.members, name]);
    }
    await loadUsers();
    await loadAuthz();
    return cred;
  }
  async function resetPassword(name: string, password: string | undefined) {
    const cred = await api.usersResetPassword(NODE, name, password);
    await copyText(cred.password);
    pod.result({ id: "srv-reset", wcPath: null, title: `已重置 ${name} 的密码`, sub: "新密码已复制到剪贴板" });
    return cred;
  }
  async function removeUser(name: string) {
    await api.usersRemove(NODE, name);
    await Promise.all([loadUsers(), loadAuthz()]);
    if (selPerson.value === name) selPerson.value = null;
    pod.result({ id: "srv-user-del", wcPath: null, title: `已删除用户 ${name}`, ttl: 6000 });
  }
  async function addGroup(name: string, members: string[]) {
    await api.usersGroupAdd(NODE, name);
    if (members.length) await api.usersGroupSetMembers(NODE, name, members);
    await Promise.all([loadUsers(), loadAuthz()]);
  }
  async function setMembers(group: string, members: string[]) {
    await api.usersGroupSetMembers(NODE, group, [...members]);
    await Promise.all([loadUsers(), loadAuthz()]);
  }
  async function removeGroup(name: string) {
    await api.usersGroupRemove(NODE, name);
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

  const dirty = computed(() => !!snapshot.value && workText.value !== snapshot.value.text);
  const rawErrors = computed(() => (rawMode.value ? (rawParse.value?.errors ?? []) : []));
  const dirtyCount = computed(() => {
    const a = cellMap(snapshot.value?.parsed ?? null);
    const b = cellMap(workParsed.value);
    let n = 0;
    for (const k of new Set([...a.keys(), ...b.keys()])) if (a.get(k) !== b.get(k)) n++;
    return n || (dirty.value ? 1 : 0);
  });

  function cellMap(p: AuthzParsed | null): Map<string, string> {
    const m = new Map<string, string>();
    for (const s of p?.sections ?? []) if (s.repo === null || s.repo === curRepo.value) for (const r of s.rules) m.set(`${s.path}\u0000${r.principal}`, r.access);
    return m;
  }
  function resetAcl() {
    snapshot.value = null;
    workText.value = "";
    workParsed.value = null;
    extraPaths.value = [];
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
    snapshot.value = await api.authzGet(NODE);
    if (keepWork === null) {
      workText.value = snapshot.value.text;
      workParsed.value = snapshot.value.parsed;
    }
    backupsAuthz.value = await api.authzBackups(NODE).catch(() => []);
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
  /** Set one cell: `access` null removes the principal's own rule (follow the parent). */
  async function setCell(path: string, principal: string, access: "rw" | "r" | "" | null) {
    const sec = workParsed.value?.sections.find((s) => s.path === path && (s.repo === null || s.repo === curRepo.value));
    const rules: AuthzRule[] = (sec?.rules ?? []).filter((r) => r.principal !== principal).map((r) => ({ ...r }));
    if (access !== null) {
      const at = (sec?.rules ?? []).findIndex((r) => r.principal === principal);
      const next = { principal, access };
      if (at >= 0) rules.splice(Math.min(at, rules.length), 0, next);
      else rules.push(next);
    }
    const text = await api.authzApplyEdits(NODE, [{ repo: sec?.repo ?? null, path, rules: rules.length ? rules : null }], workText.value);
    await setWorkText(text);
    extraPaths.value = extraPaths.value.filter((p) => p !== path || !rules.length);
    void loadEffective();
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
    pod.result({ id: "srv-acl-discard", wcPath: null, title: "已放弃权限改动", sub: "authz 没有变化", ttl: 3000 });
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

  const paths = computed(() => {
    const set = new Set<string>(["/"]);
    for (const s of workParsed.value?.sections ?? []) if (s.repo === null || s.repo === curRepo.value) set.add(s.path);
    for (const p of extraPaths.value) set.add(p);
    return sortPaths([...set]);
  });
  const columns = computed(() => [...(workParsed.value?.groups ?? []).map((g) => `@${g.name}`), "*"]);
  /** The cell of a path x principal, with inheritance from the nearest ancestor that names the principal. */
  function cellOf(path: string, principal: string, parsed: AuthzParsed | null = workParsed.value): Cell {
    const secs = (parsed?.sections ?? []).filter((s) => s.repo === null || s.repo === curRepo.value);
    for (let p: string | null = path; p; p = parentOf(p)) {
      const r = secs.find((s) => s.path === p)?.rules.find((x) => x.principal === principal);
      if (r) return { v: r.access, inh: p !== path, from: p };
    }
    return { v: "", inh: true, from: null };
  }
  const originalCell = (path: string, principal: string) => cellOf(path, principal, snapshot.value?.parsed ?? null);
  const changedCell = (path: string, principal: string) => {
    const a = originalCell(path, principal);
    const b = cellOf(path, principal);
    return a.v !== b.v || a.inh !== b.inh;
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
          const e = await api.authzEffective(NODE, p, u, curRepo.value ?? undefined);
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
      const text = rollback ? await api.authzBackupText(NODE, rollback.id) : workText.value;
      reviewText.value = text;
      preview.value = await api.authzPreview(NODE, text, snapshot.value?.sha256);
    } catch (e) {
      previewError.value = toCommandError(e).message;
    } finally {
      previewBusy.value = false;
    }
  }
  const reviewText = ref("");
  async function reloadForReview() {
    // Take the file as it is now and replay the user's cell changes on top of it.
    const before = snapshot.value?.parsed ?? null;
    const mine = workParsed.value;
    const fresh = await api.authzGet(NODE);
    const edits: { repo: string | null; path: string; rules: AuthzRule[] | null }[] = [];
    const bm = cellMap(before);
    const mm = cellMap(mine);
    const touched = new Set<string>();
    for (const k of new Set([...bm.keys(), ...mm.keys()])) if (bm.get(k) !== mm.get(k)) touched.add(k.split("\u0000")[0]);
    snapshot.value = fresh;
    let text = fresh.text;
    for (const p of touched) {
      const rules = mine?.sections.find((s) => s.path === p && (s.repo === null || s.repo === curRepo.value))?.rules ?? [];
      edits.push({ repo: null, path: p, rules: rules.length ? plain(rules) : null });
    }
    if (edits.length) text = await api.authzApplyEdits(NODE, edits, fresh.text);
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
      const res = rollback ? await api.authzRollback(NODE, rollback.id, snapshot.value?.sha256) : await api.authzSave(NODE, text, snapshot.value?.sha256);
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
        title: rollback ? "已回滚权限" : "已保存权限",
        sub: rollback ? "回滚前的文件也备份了" : "旧文件已备份",
        seconds: 6,
        onUndo: () => void (backupId ? undoSave(backupId) : undefined),
        onView: () => void openBackups(true),
        viewLabel: "查看备份",
      });
    } catch (e) {
      saving.value = null;
      const err = toCommandError(e);
      if (err.kind === "authz_changed") await openReview();
      else previewError.value = err.message;
    } finally {
      window.clearInterval(tick);
      saving.value = null;
    }
  }
  async function undoSave(backupId: string) {
    try {
      await api.authzRollback(NODE, backupId, undefined);
      await loadAuthz();
      workText.value = snapshot.value?.text ?? "";
      workParsed.value = snapshot.value?.parsed ?? null;
      pod.result({ id: "srv-acl-undo", wcPath: null, title: "已撤销保存", sub: "权限回到保存前的样子" });
    } catch (e) {
      pod.result({ id: "srv-acl-undo", wcPath: null, tone: "err", title: "没能撤销", sub: toCommandError(e).message });
    }
  }
  /** Refreshes the authz backup list; with `show` it also opens the history menu. */
  async function openBackups(show = false) {
    backupsAuthz.value = await api.authzBackups(NODE).catch(() => []);
    if (show) (document.querySelector("[data-acl-baks]") as HTMLElement | null)?.click();
  }

  // ----- protect branch -----
  const protectPreview = ref<Awaited<ReturnType<typeof api.authzProtectPreview>> | null>(null);
  const protectBusy = ref(false);
  async function runProtect(p: { target: string; adminGroup: string; writable?: string[]; restrictedGroups?: string[] }) {
    protectBusy.value = true;
    try {
      protectPreview.value = await api.authzProtectPreview(NODE, plain({ repo: curRepo.value, ...p, baseText: workText.value, baseSha256: snapshot.value?.sha256 }));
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
      title: bad ? "authz 原文有错误" : `权限有 ${dirtyCount.value} 处改动还没保存`,
      sub: "保存前会预览差异",
      buttons: [
        { label: "放弃", kind: "secondary", run: () => discard() },
        { label: "检查并保存", kind: "primary", run: () => void openReview(), disabled: bad },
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
  async function loadHook() {
    if (!curRepo.value) return;
    hook.value = await api.hookStatus(NODE, curRepo.value);
    if (hook.value.config) hookCfg.value = plain(hook.value.config);
    else if (!hookCfg.value.admins.length) {
      const adm = users.value?.groups.find((g) => g.name === "admins");
      hookCfg.value = { admins: [...(adm?.members ?? [])], protected: ["/trunk"], message: "只有管理员可以把分支合并到 /trunk。请把要合并的分支和版本发给管理员。" };
    }
    await loadHookPreview();
  }
  async function loadHookPreview() {
    if (!curRepo.value) return;
    try {
      hookPv.value = await api.hookPreview(NODE, curRepo.value, plain(hookCfg.value));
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
      hook.value = await api.hookInstall(NODE, curRepo.value, plain(hookCfg.value));
      window.clearInterval(tick);
      hookStep.value = 3;
      const t = await api.hookSelftest(NODE, curRepo.value);
      hookSelf.value = t;
      hookStep.value = 4;
      await new Promise((r) => window.setTimeout(r, 300));
      dlg.value = null;
      hookResultPod(t);
    } catch (e) {
      hookError.value = toCommandError(e).message;
    } finally {
      window.clearInterval(tick);
      hookStep.value = null;
      hookBusy.value = "";
    }
  }
  function hookResultPod(t: HookSelftest) {
    if (t.ok) pod.result({ id: "srv-hook", wcPath: null, title: "钩子已安装，自检通过", sub: "普通账号合并到 /trunk 会被拒绝", ttl: 5000 });
    else pod.result({ id: "srv-hook", wcPath: null, tone: "err", title: "钩子装好了，但自检没通过", sub: "现在所有提交都会被拒绝", buttons: [{ label: "关闭", kind: "secondary", run: () => pod.clear("srv-hook") }] });
  }
  async function selftest() {
    if (!curRepo.value) return;
    hookBusy.value = "selftest";
    const id = pod.task({ id: "srv-hook-t", wcPath: null, title: "正在自检", sub: "3 个测试事务" });
    try {
      hookSelf.value = await api.hookSelftest(NODE, curRepo.value);
      pod.clear(id);
      if (hookSelf.value.ok) pod.result({ id: "srv-hook-t2", wcPath: null, title: "自检通过", sub: "3 个测试事务的结果都符合预期", ttl: 4000 });
      else hookResultPod(hookSelf.value);
    } catch (e) {
      pod.clear(id);
      pod.result({ id: "srv-hook-t2", wcPath: null, tone: "err", title: "自检没能运行", sub: toCommandError(e).message });
    } finally {
      hookBusy.value = "";
    }
  }
  async function saveHookConfig() {
    if (!curRepo.value) return;
    hookBusy.value = "install";
    try {
      hook.value = await api.hookInstall(NODE, curRepo.value, plain(hookCfg.value));
      await selftest();
    } catch (e) {
      pod.result({ id: "srv-hook", wcPath: null, tone: "err", title: "没能保存配置", sub: toCommandError(e).message });
    } finally {
      hookBusy.value = "";
    }
  }
  async function fixHookPermissions() {
    if (!curRepo.value) return;
    hookBusy.value = "install";
    try {
      const fixed = hook.value?.permission_issues ?? [];
      hook.value = await api.hookFixPermissions(NODE, curRepo.value);
      hookSelf.value = await api.hookSelftest(NODE, curRepo.value);
      pod.result(
        hookSelf.value.ok
          ? { id: "srv-hook", wcPath: null, title: "已修正配置文件权限，自检通过", sub: `${fixed.join("、")} 的权限已修正（脚本 755，配置 644）`, ttl: 5000 }
          : { id: "srv-hook", wcPath: null, tone: "err", title: "权限已修正，但自检还没通过", sub: "看左边的自检结果" },
      );
    } catch (e) {
      pod.result({ id: "srv-hook", wcPath: null, tone: "err", title: "没能修正权限", sub: toCommandError(e).message });
    } finally {
      hookBusy.value = "";
    }
  }
  async function uninstallHook() {
    if (!curRepo.value) return;
    hookBusy.value = "uninstall";
    try {
      hook.value = await api.hookUninstall(NODE, curRepo.value);
      hookSelf.value = null;
      dlg.value = null;
      pod.result({ id: "srv-hook", wcPath: null, title: "已卸载钩子", sub: "pre-commit 恢复成安装前的样子", ttl: 4000 });
      await loadHookPreview();
    } catch (e) {
      hookError.value = toCommandError(e).message;
    } finally {
      hookBusy.value = "";
    }
  }

  // ---------- backups ----------
  const backups = ref<BackupEntry[]>([]);
  const bakRunning = ref<BackupProgress | "start" | null>(null);
  const freshBackup = ref<string | null>(null);
  async function loadBackups() {
    if (!curRepo.value) return;
    backups.value = (await api.backupList(NODE, curRepo.value)).sort((a, b) => (b.time ?? 0) - (a.time ?? 0));
  }
  async function backupNow() {
    const repo = curRepo.value;
    if (!repo) return;
    bakRunning.value = "start";
    pod.task({ id: "srv-bak", wcPath: null, title: `正在备份 ${repo}`, sub: "svnadmin hotcopy" });
    const off = await api.onBackupProgress((p) => {
      if (p.repo !== repo) return;
      bakRunning.value = p;
      pod.progress("srv-bak", null, p.line ? `svnadmin hotcopy，${p.line}` : "svnadmin hotcopy");
    });
    try {
      const e = await api.backupCreate(NODE, repo);
      await loadBackups();
      freshBackup.value = e.id;
      window.setTimeout(() => (freshBackup.value = null), 1500);
      pod.clear("srv-bak");
      pod.result({ id: "srv-bak-done", wcPath: null, title: `已备份 ${repo}`, sub: `${e.revision != null ? `r${e.revision}，` : ""}${formatBytes(e.size_bytes)}`, ttl: 4000 });
    } catch (e) {
      const err = toCommandError(e);
      await loadBackups().catch(() => undefined);
      pod.clear("srv-bak");
      const failed = backups.value.find((b) => !b.ok);
      pod.result({
        id: "srv-bak-fail",
        wcPath: null,
        tone: "err",
        title: `备份失败：${err.message.split("\n")[0].slice(0, 40)}`,
        sub: "仓库没有变化",
        buttons: [
          { label: "查看原因", kind: "link", run: () => (dlg.value = { kind: "bakWhy", entry: failed ?? ({ repo, id: "", path: "", time: null, size_bytes: 0, revision: null, how: "manual", ok: false, error: err.message } as BackupEntry) }) },
          { label: "重试", kind: "secondary", run: () => { pod.clear("srv-bak-fail"); void backupNow(); } },
        ],
      });
    } finally {
      off();
      bakRunning.value = null;
    }
  }
  async function restoreBackup(entry: BackupEntry, confirm: string) {
    const id = pod.task({ id: "srv-restore", wcPath: null, title: `正在恢复 ${entry.repo}`, sub: "先备份现在的仓库" });
    dlg.value = null;
    try {
      const r = await api.backupRestore(NODE, entry.repo, entry.id, confirm);
      pod.clear(id);
      await Promise.all([loadBackups(), openRepo(entry.repo), refreshRepos()]);
      pod.result({ id: "srv-restored", wcPath: null, title: `已恢复到 r${r.revision_after ?? entry.revision ?? "?"}`, sub: "恢复前的仓库已另存一份备份", ttl: 6000 });
    } catch (e) {
      pod.clear(id);
      pod.result({ id: "srv-restored", wcPath: null, tone: "err", title: "恢复没有完成", sub: toCommandError(e).message });
    }
  }
  async function deleteBackup(entry: BackupEntry) {
    await api.backupDelete(NODE, entry.repo, entry.id);
    await loadBackups();
  }
  async function setSchedule(s: { enabled?: boolean; time?: string; keep?: number; weekdays?: number[] }) {
    node.value = await api.serverNodeSet(NODE, { schedule: s });
  }
  async function setBackupDir(dir: string) {
    node.value = await api.serverNodeSet(NODE, { backup_dir: dir });
    await loadBackups();
  }
  let offSched: (() => void) | null = null;
  async function listenSchedule() {
    if (offSched) return;
    offSched = await api.onScheduledBackup((r) => {
      pod.result(
        r.ok
          ? { id: `srv-sched-${r.repo}`, wcPath: null, title: `定时备份完成：${r.repo}`, ttl: 4000 }
          : { id: `srv-sched-${r.repo}`, wcPath: null, tone: "err", title: `定时备份失败：${r.repo}`, sub: r.error ?? undefined },
      );
      if (curRepo.value === r.repo) void loadBackups();
    });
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
      pod.result({ id: "srv-checkout-ok", wcPath: null, title: "检出完成", sub: `${o.user} 的账号已交给 svn 保存` });
    } catch (e) {
      const err = toCommandError(e);
      c.phase = "form";
      if (err.kind === "cancelled") pod.result({ id: "checkout-cancelled", wcPath: null, title: "已取消检出", sub: "已下载的文件已删除" });
      else
        pod.result({
          id: "srv-checkout-fail",
          wcPath: null,
          tone: "err",
          title: err.kind === "auth_required" ? `${o.user} 的用户名或密码不对` : err.kind === "authz_denied" ? `${o.user} 没有读取这个地址的权限` : "检出失败",
          sub: err.message.split("\n")[0].slice(0, 120),
        });
    } finally {
      off();
    }
  }

  return {
    node, tools, status, repos, loaded, loadError, starting, setupDone, dlg, tab, newRepoName, swapKey,
    localState, toolPath, svnVersion, canManageRepos,
    load, refreshRepos, refreshCurrent, markSetup, start, stop, saveConf, useOtherPort, afterInstall,
    curRepo, repoInfo, repoUrls, openRepo, createRepo, deleteRepo,
    users, selPerson, peopleView, loadUsers, addUser, resetPassword, removeUser, addGroup, setMembers, removeGroup, groupsOf,
    snapshot, workText, workParsed, extraPaths, rawMode, rawParse, rawErrors, backupsAuthz, effective, freshPaths, saving, preview, previewBusy, previewError, reviewText,
    dirty, dirtyCount, paths, columns, loadAuthz, setWorkText, setCell, addPath, discard, setRaw, cellOf, changedCell, originalCell, loadEffective, selectPerson,
    openReview, reloadForReview, saveAuthz, openBackups, protectPreview, protectBusy, runProtect, applyProtect, podDirty,
    hook, hookPv, hookSelf, hookBusy, hookStep, hookError, hookCfg, loadHook, loadHookPreview, installHook, selftest, saveHookConfig, fixHookPermissions, uninstallHook,
    backups, bakRunning, freshBackup, loadBackups, backupNow, restoreBackup, deleteBackup, setSchedule, setBackupDir, listenSchedule,
    connectClient,
  };
});

export { accessRank };
