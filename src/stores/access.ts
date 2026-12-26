import { defineStore } from "pinia";
import { tick } from "../api/authSession";
import { nextTick, reactive, ref } from "vue";
import {
  bugtraqManualRemove,
  bugtraqManualSet,
  bugtraqMatch,
  bugtraqRules,
  clientCertInspect,
  clientCertList,
  clientCertReminders,
  clientCertRemove,
  clientCertSet,
  historyCacheBuild,
  historyCacheClear,
  historyCacheRebuild,
  historyCacheStatus,
  historyCacheUpdate,
  onHistoryCacheProgress,
  onSvnProgress,
  settingsGet,
  settingsSet,
  sshInfo,
  sshTest,
  sshTrustHost,
  svnCancel,
  svnUpgrade,
  toCommandError,
  wcFormatCheck,
} from "../api/svn";
import { runWithAuth } from "../api/runWithAuth";
import type {
  BugtraqManualRule,
  BugtraqMatch,
  BugtraqRules,
  CertDetails,
  ClientCertEntry,
  CommandError,
  HistoryCacheStatus,
  SshInfo,
  SshProgram,
  SshTestResult,
  WcFormat,
} from "../api/types";
import { formatFromText, hostOf, mb, ruleKey, sshShort } from "../utils/access";
import { usePodStore } from "./pod";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { t } from "../i18n";

/** What the format card shows: the working copy is older or newer than the local svn. */
export interface FormatIssue {
  kind: "old" | "new";
  format: number | null;
  expected: number | null;
  wcSvn: string | null;
  svnVersion: string | null;
  raw: string;
}

export interface UpgradeState {
  phase: "idle" | "running" | "done" | "fail";
  /** The folder being upgraded now. */
  dir: string;
  count: number;
  error: CommandError | null;
}

const isFormatErr = (e: CommandError | null | undefined) => !!e && (e.kind === "wc_too_old" || e.kind === "wc_too_new");

export const useAccessStore = defineStore("access", () => {
  const pod = usePodStore();

  // =========================== A. working copy format ===========================
  const format = ref<Record<string, WcFormat>>({});
  /** Format errors seen on any command (the working copy's status, the log, ...). */
  const seen = ref<Record<string, CommandError>>({});
  const upgrades = ref<Record<string, UpgradeState>>({});
  /** The user pressed 重新检测 and the answer did not change. */
  const redetected = ref<Record<string, string>>({});

  function issueFromError(e: CommandError): FormatIssue {
    const item = formatFromText(e.message);
    return {
      kind: e.kind === "wc_too_new" ? "new" : "old",
      format: e.wc_format ?? item.format,
      expected: e.expected_format ?? null,
      wcSvn: e.wc_svn_version ?? null,
      svnVersion: e.svn_version ?? item.client,
      raw: e.message,
    };
  }

  /** The format problem of a working copy, from the cheap format check or from any error seen on it. */
  function issueOf(path: string | null | undefined): FormatIssue | null {
    if (!path) return null;
    const err = [useWcStore().errors[path], seen.value[path], useWorkspaceStore().list.find((w) => w.path === path)?.error].find(isFormatErr);
    const f = format.value[path];
    if (f) {
      if (f.state === "ok") return null;
      const fromErr = err ? issueFromError(err) : null;
      return {
        kind: f.state === "too_new" ? "new" : "old",
        format: f.format,
        expected: f.expected_format ?? fromErr?.expected ?? null,
        wcSvn: f.wc_svn_version ?? fromErr?.wcSvn ?? null,
        svnVersion: f.svn_version ?? fromErr?.svnVersion ?? null,
        raw: fromErr?.raw ?? "",
      };
    }
    return err ? issueFromError(err) : null;
  }
  const upgradeOf = (path: string | null | undefined): UpgradeState | null => (path ? upgrades.value[path] ?? null : null);

  function noteError(path: string, err: CommandError) {
    if (isFormatErr(err)) seen.value[path] = err;
  }
  async function checkFormat(path: string) {
    try {
      const f = await wcFormatCheck(path);
      format.value[path] = f;
      if (f.state === "ok") delete seen.value[path];
    } catch {
      /* not a working copy any more, or no backend: nothing to say */
    }
  }
  async function checkAllFormats(paths: string[]) {
    await Promise.all(paths.map((p) => checkFormat(p)));
  }

  async function upgrade(path: string, name = "") {
    const cur = upgrades.value[path];
    if (cur?.phase === "running") return;
    upgrades.value[path] = { phase: "running", dir: "", count: 0, error: null };
    const id = `upgrade:${path}`;
    pod.task({ id, wcPath: path, title: () => t("正在升级 {name}", { name: name || t("工作副本") }), sub: "svn upgrade", sideText: () => t("正在升级…"), progress: null });
    let off: (() => void) | null = null;
    try {
      off = await onSvnProgress((p) => {
        if (p.op !== "upgrade") return;
        const m = /Upgraded '(.+)'/.exec(p.line);
        const st = upgrades.value[path];
        if (m && st?.phase === "running") upgrades.value[path] = { ...st, dir: m[1], count: st.count + 1 };
      });
      const res = await svnUpgrade(path);
      const st = upgrades.value[path];
      upgrades.value[path] = { phase: "done", dir: st?.dir ?? "", count: res.upgraded || st?.count || 0, error: null };
      pod.clear(id);
      const after = res.format_after ?? 31;
      // The card fades out (260ms), then the working copy opens.
      await new Promise((r) => window.setTimeout(r, document.documentElement.classList.contains("rm") ? 0 : 260));
      delete seen.value[path];
      delete useWcStore().errors[path];
      delete upgrades.value[path];
      await checkFormat(path);
      void useWorkspaceStore().load();
      void useWcStore().refresh(path);
      pod.result({ id: `upgraded:${path}`, wcPath: path, tone: "ok", ttl: 5000, title: () => t("已升级到格式 {after}", { after }), sub: () => t("svn 1.7 及更早的客户端不能再打开它") });
    } catch (e) {
      pod.clear(id);
      upgrades.value[path] = { phase: "fail", dir: "", count: 0, error: toCommandError(e) };
    } finally {
      off?.();
    }
  }
  function clearUpgradeFailure(path: string) {
    delete upgrades.value[path];
  }
  function setRedetected(path: string, text: string) {
    redetected.value[path] = text;
  }

  // =========================== B. client certificates ===========================
  const certs = ref<ClientCertEntry[]>([]);
  const certsLoaded = ref(false);
  /** When a server's saved certificate last changed in this session: a request sent before that has not tried it. */
  const certChanged = new Map<string, number>();
  async function loadCerts() {
    try {
      const list = await clientCertList();
      if (certsLoaded.value) {
        const before = new Set(certs.value.map((c) => JSON.stringify(c)));
        for (const c of list) if (!before.has(JSON.stringify(c))) certChanged.set(c.server, tick());
      }
      certs.value = list;
    } catch {
      certs.value = [];
    } finally {
      certsLoaded.value = true;
    }
  }

  /** The certificate dialog: ask (the server wants one), rejected (it refused ours), add (from settings). */
  const certDlg = reactive({
    open: false,
    mode: "ask" as "ask" | "rejected" | "add",
    server: "",
    action: "",
    file: "",
    pass: "",
    remember: true,
    busy: false,
    fileError: "",
    passError: "",
    error: "",
    rejected: null as CommandError | null,
    details: null as CertDetails | null,
    /** The entry the server refused. */
    entry: null as ClientCertEntry | null,
  });
  /** Requests waiting for a certificate, one per server; the first one is on screen. */
  interface CertAsk {
    server: string;
    action: string;
    rejected: CommandError | null;
    since: number;
    promise: Promise<ClientCertEntry | null>;
    resolve: (e: ClientCertEntry | null) => void;
  }
  const certAsks: CertAsk[] = [];

  function resetCertDlg(over: Partial<typeof certDlg>) {
    Object.assign(certDlg, { file: "", pass: "", remember: true, busy: false, fileError: "", passError: "", error: "", rejected: null, details: null, entry: null, action: "", ...over });
  }
  /** The certificate saved for `server` after `since` (so not the one the request was refused with), if any. */
  function certSince(server: string, since: number): ClientCertEntry | null {
    return (certChanged.get(server) ?? 0) > since ? (certs.value.find((c) => c.server === server) ?? null) : null;
  }
  function showCert() {
    while (certAsks.length) {
      const a = certAsks[0];
      const ready = certSince(a.server, a.since);
      if (!ready) {
        resetCertDlg({ open: true, mode: a.rejected ? "rejected" : "ask", server: a.server, action: a.action, rejected: a.rejected, entry: certs.value.find((c) => c.server === a.server) ?? null });
        return;
      }
      certAsks.shift();
      a.resolve(ready);
    }
  }
  function answerCert(entry: ClientCertEntry | null) {
    certDlg.open = false;
    certAsks.shift()?.resolve(entry);
    // A tick later, so the dialog sees "closed" first and resets itself.
    if (certAsks.length) void nextTick(showCert);
  }
  /** `since`: `tick()` of when the refused command was sent. */
  function requestCert(opts: { server: string; action?: string; rejected?: CommandError | null; since?: number }): Promise<ClientCertEntry | null> {
    const same = certAsks.find((a) => a.server === opts.server);
    if (same) return same.promise;
    const since = opts.since ?? tick();
    const ready = certSince(opts.server, since);
    if (ready) return Promise.resolve(ready);
    let resolve!: CertAsk["resolve"];
    const promise = new Promise<ClientCertEntry | null>((r) => (resolve = r));
    certAsks.push({ server: opts.server, action: opts.action ?? "", rejected: opts.rejected ?? null, since, promise, resolve });
    if (certAsks.length === 1) showCert();
    return promise;
  }
  /** From the rejected screen: choose another certificate. */
  function chooseAnother() {
    const server = certDlg.server;
    const action = certDlg.action;
    resetCertDlg({ open: true, mode: "ask", server, action });
  }
  function addCert() {
    if (certAsks.length) return;
    resetCertDlg({ open: true, mode: "add", server: "" });
  }
  function cancelCert() {
    if (!certDlg.open) return;
    if (certDlg.mode === "add") certDlg.open = false;
    else answerCert(null);
  }
  async function pickCertFile(file: string) {
    certDlg.file = file;
    certDlg.fileError = "";
    certDlg.passError = "";
    certDlg.error = "";
    certDlg.pass = "";
    // A file without a private key can be told at once (no passphrase asked for yet).
    if (/\.(cer|crt|pem|der)$/i.test(file)) certDlg.fileError = t("这个文件里只有证书、没有私钥。要用带私钥的 .p12 或 .pfx，.cer 和 .crt 不行");
  }
  async function submitCert() {
    if (certDlg.busy || !certDlg.file || certDlg.fileError) return;
    const server = certDlg.server.trim();
    if (!server) return;
    certDlg.busy = true;
    certDlg.passError = "";
    certDlg.error = "";
    const asking = certAsks[0];
    try {
      const entry = await clientCertSet(server, certDlg.file, certDlg.pass, certDlg.remember);
      await loadCerts();
      // Saving the same file again (a new passphrase) leaves the entry as it was, so mark it here too.
      certChanged.set(entry.server, tick());
      // Cancelled while it was being saved: the dialog now belongs to someone else.
      if (certAsks[0] !== asking || !certDlg.open) return;
      certDlg.busy = false;
      certDlg.pass = "";
      if (certDlg.mode === "add") {
        certDlg.open = false;
        pod.result({ id: "cert-added", wcPath: null, tone: "ok", title: () => t("已保存客户端证书"), sub: hostOf(server) });
      } else answerCert(entry);
    } catch (e) {
      if (certAsks[0] !== asking) return;
      const err = toCommandError(e);
      certDlg.busy = false;
      if (err.kind === "cert_bad_passphrase") certDlg.passError = t("口令不对，打不开这个证书");
      else if (err.kind === "cert_no_key") certDlg.fileError = t("这个文件里只有证书、没有私钥。要用带私钥的 .p12 或 .pfx，.cer 和 .crt 不行");
      else certDlg.error = err.message;
    }
  }
  async function removeCert(server: string) {
    try {
      await clientCertRemove(server);
      certs.value = certs.value.filter((c) => c.server !== server);
      pod.result({ id: "cert-removed", wcPath: null, tone: "ok", title: () => t("已移除证书"), sub: hostOf(server) });
    } catch (e) {
      pod.result({ id: "cert-removed", wcPath: null, tone: "err", title: toCommandError(e).message });
    }
  }
  const certView = reactive({ open: false, entry: null as ClientCertEntry | null });
  async function inspectEntry(entry: ClientCertEntry): Promise<CertDetails | null> {
    try {
      return await clientCertInspect(entry.file, "");
    } catch {
      return null;
    }
  }
  /** Once a day for every certificate that ends within 14 days. */
  async function checkReminders() {
    try {
      for (const c of await clientCertReminders()) {
        pod.result({
          id: `cert-due:${c.server}`,
          wcPath: null,
          tone: "warn",
          persistent: true,
          title: c.expired ? () => t("{host} 的客户端证书已经过期", { host: hostOf(c.server) }) : () => t("{host} 的客户端证书 {days_left} 天后到期", { host: hostOf(c.server), days_left: c.days_left }),
          sub: () => t("到期后连不上这台服务器，请管理员发一张新的"),
          buttons: [{ label: () => t("查看"), kind: "link", run: () => void import("../router").then((m) => m.default.push("/settings?section=certs")) }],
        });
      }
    } catch {
      /* no reminders */
    }
  }

  // =========================== C. svn+ssh ===========================
  const sshDlg = reactive({ open: false, error: null as CommandError | null, url: "", busy: false, trustError: "", retry: null as null | (() => void) });
  function showSsh(err: CommandError, retry?: () => void) {
    sshDlg.error = err;
    sshDlg.url = "";
    sshDlg.busy = false;
    sshDlg.trustError = "";
    sshDlg.retry = retry ?? null;
    sshDlg.open = true;
  }
  function closeSsh() {
    sshDlg.open = false;
  }
  function retrySsh() {
    const r = sshDlg.retry;
    sshDlg.open = false;
    r?.();
  }
  async function trustSsh() {
    const e = sshDlg.error;
    if (!e || e.kind !== "ssh_host_unknown" || !e.fingerprint || !e.ssh_host) return;
    sshDlg.busy = true;
    sshDlg.trustError = "";
    try {
      await sshTrustHost(e.ssh_host, `SHA256:${e.fingerprint.sha256}`, e.ssh_port ?? null);
      sshDlg.busy = false;
      pod.result({ id: "ssh-trusted", wcPath: null, tone: "ok", title: () => t("已信任 {ssh_host}", { ssh_host: e.ssh_host ?? "" }), sub: () => t("指纹已写入 known_hosts") });
      retrySsh();
    } catch (err) {
      sshDlg.busy = false;
      sshDlg.trustError = toCommandError(err).message;
    }
  }

  /** The test inside the checkout dialog. */
  const sshProbe = reactive({
    state: "idle" as "idle" | "testing" | "ok" | "fail",
    url: "",
    result: null as SshTestResult | null,
    error: null as CommandError | null,
  });
  async function testSsh(url: string) {
    sshProbe.state = "testing";
    sshProbe.url = url;
    sshProbe.result = null;
    sshProbe.error = null;
    try {
      const r = await sshTest(url);
      if (sshProbe.url !== url) return;
      sshProbe.result = r;
      sshProbe.state = "ok";
    } catch (e) {
      if (sshProbe.url !== url) return;
      sshProbe.error = toCommandError(e);
      sshProbe.state = "fail";
    }
  }
  function resetSshProbe() {
    sshProbe.state = "idle";
    sshProbe.url = "";
    sshProbe.result = null;
    sshProbe.error = null;
  }

  const ssh = ref<SshInfo | null>(null);
  async function loadSsh() {
    try {
      ssh.value = await sshInfo();
    } catch {
      ssh.value = null;
    }
  }
  async function setSshProgram(p: SshProgram) {
    try {
      await settingsSet({ ssh_program: p });
    } catch (e) {
      pod.result({ id: "ssh-program", wcPath: null, tone: "err", title: toCommandError(e).message });
    }
    await loadSsh();
  }
  async function loadSshProgram(): Promise<SshProgram | null> {
    try {
      return (await settingsGet()).ssh_program ?? null;
    } catch {
      return null;
    }
  }

  // =========================== D. history cache ===========================
  const cache = ref<Record<string, HistoryCacheStatus>>({});
  const cacheProgress = ref<Record<string, { done: number; total: number }>>({});
  /** The user said 这次不用 for the offer card. */
  const offerDismissed = ref<Record<string, boolean>>({});
  let listening = false;
  async function ensureListening() {
    if (listening) return;
    listening = true;
    try {
      await onHistoryCacheProgress((p) => {
        cacheProgress.value[p.path] = { done: p.done, total: p.total };
        pod.progress(`cache:${p.path}`, p.total ? Math.round((p.done / p.total) * 100) : null, () => t("已存 {done} / {total} 个版本", { done: p.done, total: p.total }));
      });
    } catch {
      listening = false;
    }
  }
  async function loadCache(path: string): Promise<HistoryCacheStatus | null> {
    try {
      const s = await historyCacheStatus(path);
      cache.value[path] = s;
      if (s.building && !cacheRunning.value[path]) cacheRunning.value[path] = true;
      return s;
    } catch {
      return cache.value[path] ?? null;
    }
  }
  const cacheRunning = ref<Record<string, boolean>>({});
  const cachePaused = ref<Record<string, boolean>>({});
  /** `build` also resumes and updates. */
  async function buildCache(path: string, kind: "build" | "update" | "rebuild" = "build", name = ""): Promise<boolean> {
    if (cacheRunning.value[path]) return false;
    await ensureListening();
    cacheRunning.value[path] = true;
    cachePaused.value[path] = false;
    const id = `cache:${path}`;
    const total = cache.value[path]?.head_rev ?? 0;
    cacheProgress.value[path] = { done: cache.value[path]?.revision_count ?? 0, total };
    if (kind !== "update") pod.task({
      id,
      wcPath: path,
      title: () => t("正在缓存历史"),
      sub: total ? () => t("已存 {done} / {total} 个版本", { done: cacheProgress.value[path]?.done ?? 0, total }) : () => t("正在连接服务器"),
      progress: total ? Math.round((cacheProgress.value[path].done / total) * 100) : null,
      sideText: () => t("正在缓存历史…"),
      buttons: [{ label: () => t("暂停"), kind: "secondary", run: () => void pauseCache(path) }],
    });
    try {
      const fn = kind === "rebuild" ? historyCacheRebuild : kind === "update" ? historyCacheUpdate : historyCacheBuild;
      const s = await runWithAuth((c) => fn(path, c), { action: t("缓存 {name}", { name: name || t("历史") }) });
      cache.value[path] = s;
      pod.clear(id);
      if (cachePaused.value[path]) {
        pod.result({ id: `cache-done:${path}`, wcPath: path, tone: "info", ttl: 5000, title: () => t("已暂停缓存"), sub: () => t("已下载的部分保留，下次接着下") });
      } else if (kind !== "update") {
        pod.result({ id: `cache-done:${path}`, wcPath: path, tone: "ok", ttl: 4000, title: () => t("历史已缓存，{revision_count} 个版本，{size}", { revision_count: s.revision_count, size: mb(s.size_bytes) }), sub: () => t("搜索在本机完成") });
      }
      return true;
    } catch (e) {
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "cancelled") {
        await loadCache(path);
        pod.result({ id: `cache-done:${path}`, wcPath: path, tone: "info", ttl: 5000, title: () => t("已暂停缓存"), sub: () => t("已下载的部分保留，下次接着下") });
      } else if (err.kind !== "auth_required" && err.kind !== "cert_untrusted") {
        pod.result({ id: `cache-fail:${path}`, wcPath: path, tone: "err", persistent: true, title: () => t("缓存历史没有完成"), sub: err.message.split("\n")[0] });
      }
      return false;
    } finally {
      cacheRunning.value[path] = false;
      delete cacheProgress.value[path];
    }
  }
  async function pauseCache(path: string) {
    cachePaused.value[path] = true;
    try {
      await svnCancel("history_cache");
    } catch {
      /* it ends on its own */
    }
  }
  async function clearCache(path: string) {
    try {
      await historyCacheClear({ path });
      await loadCache(path);
    } catch (e) {
      pod.result({ id: "cache-clear", wcPath: null, tone: "err", title: toCommandError(e).message });
    }
  }
  async function clearAllCaches(paths: string[]) {
    try {
      await historyCacheClear();
      for (const p of paths) await loadCache(p);
    } catch (e) {
      pod.result({ id: "cache-clear", wcPath: null, tone: "err", title: toCommandError(e).message });
    }
  }
  const cacheComplete = (path: string | null | undefined) => (path ? cache.value[path]?.state === "complete" : false);

  // =========================== E. issue links ===========================
  const rules = ref<Record<string, BugtraqRules | null>>({});
  const rulesLoading = new Map<string, Promise<void>>();
  /** Rule texts per working copy, so a change of the rule drops the matches. */
  const matches = ref<Record<string, BugtraqMatch[]>>({});
  const pending = new Map<string, { text: string; ruleKey: string; path: string }>();
  let flushTimer = 0;

  function loadRules(path: string, force = false): Promise<void> {
    if (!force && rulesLoading.has(path)) return rulesLoading.get(path)!;
    const p = bugtraqRules(path).then(
      (r) => {
        const before = ruleKey(rules.value[path]?.rule);
        rules.value[path] = r;
        if (before !== ruleKey(r.rule)) for (const k of Object.keys(matches.value)) if (k.startsWith(`${path}\u0000`)) delete matches.value[k];
      },
      () => {
        rules.value[path] = null;
      },
    );
    rulesLoading.set(path, p);
    return p;
  }
  const ruleOf = (path: string | null | undefined) => (path ? rules.value[path]?.rule ?? null : null);

  const keyOf = (path: string, text: string) => `${path}\u0000${ruleKey(ruleOf(path))}\u0000${text}`;
  /** The issue numbers of a message (empty until the backend answered; the view updates when it does). */
  function matchesOf(path: string | null | undefined, text: string): BugtraqMatch[] | undefined {
    if (!path || !text) return undefined;
    const r = ruleOf(path);
    if (!r) return undefined;
    const k = keyOf(path, text);
    const hit = matches.value[k];
    if (hit) return hit;
    if (!pending.has(k)) {
      pending.set(k, { text, ruleKey: ruleKey(r), path });
      window.clearTimeout(flushTimer);
      flushTimer = window.setTimeout(flushMatches, 10);
    }
    return undefined;
  }
  async function flushMatches() {
    const batch = [...pending.entries()];
    pending.clear();
    await Promise.all(
      batch.map(async ([k, v]) => {
        const r = ruleOf(v.path);
        if (!r || ruleKey(r) !== v.ruleKey) return;
        try {
          matches.value[k] = await bugtraqMatch(v.text, r);
        } catch {
          matches.value[k] = [];
        }
      }),
    );
  }
  async function saveManual(path: string, rule: BugtraqManualRule) {
    const r = await bugtraqManualSet(path, rule);
    rules.value[path] = r;
    for (const k of Object.keys(matches.value)) if (k.startsWith(`${path}\u0000`)) delete matches.value[k];
    return r;
  }
  async function removeManual(path: string) {
    await bugtraqManualRemove(path);
    await loadRules(path, true);
  }

  /** Confirm once before a commit without an issue number (bugtraq:warnifnoissue). */
  const warn = reactive({ open: false });
  let warnResolve: ((go: boolean) => void) | null = null;
  function askNoIssue(): Promise<boolean> {
    warn.open = true;
    return new Promise((resolve) => {
      warnResolve = resolve;
    });
  }
  function answerNoIssue(go: boolean) {
    warn.open = false;
    warnResolve?.(go);
    warnResolve = null;
  }

  /** Open an issue address in the system browser (the status pod says so). */
  function openIssue(m: { text: string; url: string }) {
    if (import.meta.env.MODE !== "mock") window.open(m.url, "_blank", "noopener");
    pod.result({ id: "issue-opened", wcPath: null, tone: "info", ttl: 2500, title: () => t("已在浏览器里打开 {text}", { text: m.text }) });
  }
  const lastOpened = ref("");

  return {
    // A
    format,
    upgrades,
    redetected,
    issueOf,
    upgradeOf,
    noteError,
    checkFormat,
    checkAllFormats,
    upgrade,
    clearUpgradeFailure,
    setRedetected,
    // B
    certs,
    certsLoaded,
    loadCerts,
    certDlg,
    requestCert,
    chooseAnother,
    addCert,
    cancelCert,
    pickCertFile,
    submitCert,
    removeCert,
    certView,
    inspectEntry,
    checkReminders,
    // C
    sshDlg,
    showSsh,
    closeSsh,
    retrySsh,
    trustSsh,
    sshProbe,
    testSsh,
    resetSshProbe,
    ssh,
    loadSsh,
    setSshProgram,
    loadSshProgram,
    sshShort,
    // D
    cache,
    cacheProgress,
    cacheRunning,
    cachePaused,
    offerDismissed,
    loadCache,
    buildCache,
    pauseCache,
    clearCache,
    clearAllCaches,
    cacheComplete,
    ensureListening,
    // E
    rules,
    loadRules,
    ruleOf,
    matchesOf,
    saveManual,
    removeManual,
    lastOpened,
    warn,
    askNoIssue,
    answerNoIssue,
    openIssue,
  };
});
