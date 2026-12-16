// Demo mode (npm run dev:mock): a fake `window.opensvn` answers every backend command with sample data.
// Only imported when import.meta.env.MODE === "mock"; never part of the production bundle.
import type { Router } from "vue-router";
import { boot } from "../boot";
import { runWithAuth } from "../api/runWithAuth";
import { svnUpdate } from "../api/svn";
import type { AppSettings, CommandError, DiffFile, SavedAccount, SvnDetection, SvnLogEntry, SvnStatus, ThemeMode, WorkspaceEntry } from "../api/types";
import { useCommitStore } from "../stores/commit";
import { useHistoryStore } from "../stores/history";
import { useSvnStore } from "../stores/svn";
import { useUiStore } from "../stores/ui";
import { useWcStore } from "../stores/wc";
import { useWsViewStore } from "../stores/wsView";
import * as fx from "./fixtures";
import { scenarios } from "./scenarios";

export { scenarios } from "./scenarios";

const params = new URLSearchParams(window.location.search);
const scenarioName = params.get("scenario") ?? "workspace";
const info = scenarios.find((s) => s.name === scenarioName);
/** Window-size and theme variants share the behavior of the base scenario. */
const baseName = (() => {
  const stripped = scenarioName.replace(/-(dark|small)$/, "");
  return stripped !== scenarioName && scenarios.some((x) => x.name === stripped) ? stripped : scenarioName;
})();
const WITHOUT_VIBRANCY = params.get("vibrancy") === "0";
const themeParam = (params.get("theme") as ThemeMode | null) ?? info?.theme ?? "light";

const FOUND: SvnDetection = { kind: "found", path: "/opt/homebrew/bin/svn", version: "1.14.5", source: "known_path" };

function notFound(over: Partial<Extract<SvnDetection, { kind: "not_found" }>>): SvnDetection {
  return {
    kind: "not_found",
    os: "macos",
    has_brew: false,
    brew_path: null,
    linux_distro: null,
    install_hint: { method: "manual", command: null, url: null, note: "" },
    ...over,
  };
}

function detectionFor(name: string): SvnDetection {
  switch (name) {
    case "setup-brew":
    case "setup-brew-dark":
    case "setup-installing":
    case "setup-install-failed":
      return notFound({ has_brew: true, brew_path: "/opt/homebrew/bin/brew", install_hint: { method: "brew", command: "brew install subversion", url: null, note: "" } });
    case "setup-no-brew":
      return notFound({ install_hint: { method: "homebrew_missing", command: null, url: null, note: "" } });
    case "setup-linux":
      return notFound({ os: "linux", linux_distro: "ubuntu", install_hint: { method: "linux_command", command: "sudo apt install subversion", url: null, note: "" } });
    case "setup-windows":
      return notFound({
        os: "windows",
        // The backend gives no expected path for Windows, so the screen shows no path row.
        install_hint: { method: "windows_tortoise", command: null, url: "https://tortoisesvn.net/downloads.html", note: "" },
      });
    case "setup-too-old":
      return { kind: "too_old", path: "/usr/bin/svn", version: "1.7.22" };
    default:
      return FOUND;
  }
}

function initialStatus(name: string): SvnStatus[] {
  const base = [...fx.statusFirst];
  const plain = (path: string, status: string): SvnStatus => ({ path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] });
  switch (name) {
    case "ws-clean":
      return [];
    case "commit-success":
      return base.filter((x) => x.status === "modified" || x.status === "added");
    case "ws-binary":
      return [...base, plain(fx.F_PNG, "modified")];
    case "ws-too-large":
      return [...base, plain(fx.F_BIG, "modified")];
    case "ws-delete-confirm":
      return [...base, plain(fx.F_UNTRACKED2, "unversioned")];
    default:
      return base;
  }
}

const SAVED_ACCOUNTS: SavedAccount[] = [
  { realm: "<https://svn.internal.example.com:8443> Commerce Subversion", server: "https://svn.internal.example.com:8443", username: "linzhiyuan", password_cache: "keychain" },
  { realm: "<svn://repo.internal:3690> 5c1e0a9e-2b47-4f3a-9d5e-8a7f1b6c3d20", server: "svn://repo.internal:3690", username: "林致远", password_cache: "keychain" },
  { realm: "<https://svn.partner.example.org:443> Partner Repository", server: "https://svn.partner.example.org:443", username: "zhiyuan.lin", password_cache: "simple" },
];

const state = {
  accounts: (baseName === "settings-accounts-empty" || baseName === "settings" ? [] : [...SAVED_ACCOUNTS]) as SavedAccount[],
  detection: detectionFor(scenarioName),
  status: initialStatus(baseName),
  revision: baseName === "ws-clean" || baseName === "commit-success" ? 4824 : 4821,
  incoming: baseName === "ws-clean" || baseName === "commit-success" ? 0 : 3,
  frozen: baseName === "ws-loading",
  cleaned: false,
  workspaces: (scenarioName === "welcome" || scenarioName === "welcome-small" || scenarioName.startsWith("setup-")
    ? []
    : [...fx.workspaces]) as WorkspaceEntry[],
  theme: themeParam,
  svnPath: null as string | null,
  authOk: scenarioName !== "login",
  certTrusted: scenarioName !== "cert",
  cancelRequested: false,
};

const listeners = new Map<string, Set<(payload: unknown) => void>>();
async function emit(event: string, payload: unknown) {
  await Promise.resolve();
  for (const cb of listeners.get(event) ?? []) cb(payload);
}

const never = () => new Promise<never>(() => undefined);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function err(kind: CommandError["kind"], message: string, extra: Partial<CommandError> = {}): CommandError {
  return { kind, code: null, message, ...extra };
}

async function fakeCheckout(dest: string, url: string) {
  state.cancelRequested = false;
  const files = [
    "src/modules/gateway/router/ChannelDispatchController.java",
    "src/modules/gateway/router/RouteRuleLoader.java",
    "src/modules/gateway/config/application.yml",
    "src/modules/gateway/filter/SignatureVerifyFilter.java",
  ];
  for (let i = 1; i <= 24; i++) {
    if (state.cancelRequested) throw err("cancelled", "已取消");
    await emit("svn-progress", { op: "checkout", line: `A    ${files[i % files.length]}`, files_done: i * 6 });
    await sleep(120);
  }
  const name = dest.split("/").filter(Boolean).pop() ?? "checkout";
  state.workspaces.push({ path: dest, name, added_at: Date.now(), url, revision: 4821, branch: "trunk", error: null });
  return { revision: 4821 };
}

function diffFor(file: string, revision: number | null, force: boolean): DiffFile {
  if (revision != null) {
    if (file === fx.F_CLEARING) return fx.diffRevClearing;
    if (file === fx.F_EXPORTER) return fx.diffRevExporter;
    if (file === fx.F_RATE) return fx.diffRate;
    if (file === fx.F_CONFLICT) return { ...fx.diffConflict, path: file };
    return fx.genDiff(file, 14, 2, file.includes("/Added") || file.endsWith("Test.java"));
  }
  if (file === fx.F_CLEARING) return fx.diffClearingRule;
  if (file === fx.F_RATE) return fx.diffRate;
  if (file === fx.F_CONFLICT) return fx.diffConflict;
  if (file === fx.F_PNG) return fx.diffBinary;
  if (file === fx.F_BIG) return force ? fx.genDiff(file, 220, 140) : fx.diffTooLarge;
  if (file === fx.F_REFUND) return fx.genDiff(file, 48, 0, true);
  if (file === fx.F_MAPPER) return fx.genDiff(file, 12, 4);
  return fx.genDiff(file, 6, 2);
}

function filterLog(a: Record<string, any>): SvnLogEntry[] {
  let list = fx.log;
  if (a.author) list = list.filter((e) => e.author === a.author);
  if (a.search) {
    const q = String(a.search).toLowerCase();
    list = list.filter((e) => e.message.toLowerCase().includes(q) || e.changed_paths.some((p) => p.path.toLowerCase().includes(q)));
  }
  if (a.sinceDays) {
    const cutoff = fx.refNow().getTime() - Number(a.sinceDays) * 86400000;
    list = list.filter((e) => new Date(e.date).getTime() >= cutoff);
  }
  if (a.target) list = list.filter((e) => fx.revisionFiles(e.revision).some((f) => f.path === a.target));
  if (a.before) list = list.filter((e) => e.revision < Number(a.before));
  return list.slice(0, Number(a.limit ?? 50));
}

const REALM = "<https://svn.internal.example.com:8443> Commerce Subversion";
const CERT = {
  host: "svn.internal.example.com",
  fingerprint: "a4:9f:2c:7e:18:d1:0b:55:6a:3f:c2:81:94:e0:17:4b:d3:20:8c:6e",
  valid_from: "2026-01-01",
  valid_until: "2028-01-01",
  issuer: "Commerce Tech Internal Root Authority",
  failures: ["unknown-ca"],
};

function handler(cmd: string, payload: unknown): unknown {
  const a = (payload ?? {}) as Record<string, any>;
  switch (cmd) {
    case "svn_detect":
      return scenarioName === "setup-checking" ? never() : state.detection;
    case "svn_set_custom_path":
      state.svnPath = a.path;
      state.detection = { kind: "found", path: a.path, version: "1.14.5", source: "custom" };
      return state.detection;
    case "svn_install_brew":
      return (async () => {
        const lines = scenarioName === "setup-install-failed" ? fx.installFailedLines : fx.installLogLines;
        for (const [i, line] of lines.entries()) {
          await emit("svn-install-log", { stream: scenarioName === "setup-install-failed" && i >= 3 ? "stderr" : "stdout", line });
        }
        if (scenarioName === "setup-installing") return never();
        await sleep(30);
        return scenarioName === "setup-install-failed" ? 1 : 0;
      })();
    case "app_info":
      return { version: "0.1.0", svn: state.detection, platform: "macos", vibrancy: !WITHOUT_VIBRANCY };
    case "settings_get":
      return { theme: state.theme, svn_path: state.svnPath } satisfies AppSettings;
    case "settings_set":
      Object.assign(state, a.patch?.theme ? { theme: a.patch.theme } : {});
      return { theme: state.theme, svn_path: state.svnPath } satisfies AppSettings;
    case "workspace_list":
      return state.workspaces;
    case "workspace_add": {
      const name = String(a.path).split("/").filter(Boolean).pop() ?? "工作副本";
      const e: WorkspaceEntry = { path: a.path, name, added_at: Date.now(), url: `svn://repo.internal/commerce/${name}/trunk`, revision: 1, branch: "trunk", error: null };
      state.workspaces.push(e);
      return e;
    }
    case "workspace_remove":
      state.workspaces = state.workspaces.filter((w) => w.path !== a.path);
      return null;
    case "svn_status": {
      if (a.path !== fx.workspaces[0].path) return [];
      if (state.frozen) return never();
      if (baseName === "ws-error-empty") throw err("empty_output", "svn 命令没有任何输出");
      if (baseName === "ws-error-locked" && !state.cleaned) {
        throw err(
          "locked",
          "svn: E155004: Working copy '/Users/lin/work/settlement' locked.\nsvn: E155004: Run 'svn cleanup' to remove locks.",
          { code: "E155004" },
        );
      }
      return state.status;
    }
    case "svn_info": {
      const w = state.workspaces.find((x) => x.path === a.path) ?? fx.workspaces[0];
      return { path: w.path, url: w.url, repository_root: "svn://repo.internal/commerce", revision: w.path === fx.workspaces[0].path ? state.revision : w.revision, node_kind: "dir", schedule: "normal" };
    }
    case "svn_diff":
      return diffFor(String(a.file), a.revision ?? null, a.force === true);
    case "svn_diff_stats":
      return fx.diffStats.filter((d) => state.status.some((x) => x.path === d.path));
    case "svn_revert": {
      const gone = new Set<string>(a.files);
      state.status = state.status.filter((x) => !gone.has(x.path));
      return null;
    }
    case "svn_add":
      state.status = state.status.map((x) => (a.files.includes(x.path) ? { ...x, status: "added", status_code: "added" } : x));
      return null;
    case "svn_cleanup":
      state.cleaned = true;
      return null;
    case "svn_delete_unversioned": {
      const gone = new Set<string>(a.files);
      state.status = state.status.filter((x) => !gone.has(x.path));
      return null;
    }
    case "svn_update":
    case "svn_commit":
    case "svn_log":
    case "svn_incoming_log":
    case "svn_blame":
    case "svn_revision_files":
    case "svn_incoming_count": {
      const cred = a.credentials as { password?: string } | null;
      if (scenarioName === "login" && !state.authOk) {
        if (!cred || cred.password !== "demo-password") throw err("auth_required", "需要认证", { realm: REALM });
        state.authOk = true;
      }
      if (scenarioName === "cert" && !state.certTrusted) throw err("cert_untrusted", "服务器证书不受信任", { cert: CERT });
      switch (cmd) {
        case "svn_update":
          return (async () => {
            if (baseName === "ws-updating") {
              await emit("svn-progress", { op: "update", line: "U    src/modules/settlement/service/ClearingRuleService.java", files_done: 1 });
              await emit("svn-progress", { op: "update", line: "U    src/modules/settlement/config/渠道费率对照表.json", files_done: 2 });
              return never();
            }
            for (let i = 1; i <= 3; i++) {
              await emit("svn-progress", { op: "update", line: `U    src/modules/settlement/file${i}.java`, files_done: i });
              await sleep(150);
            }
            state.revision = 4824;
            state.incoming = 0;
            return { revision: 4824, changed: 3, conflicts: baseName === "ws-updated-conflict" ? [fx.F_CONFLICT] : [] };
          })();
        case "svn_commit": {
          if (baseName === "commit-submitting" || baseName === "commit-submitting-small") {
            // Same events the real backend sends: listing, then uploading content (stops at 2 / 4).
            void (async () => {
              const files = a.files as string[];
              for (let i = 0; i < files.length; i++) {
                await emit("svn-progress", { op: "commit", line: files[i], files_done: i + 1, phase: "prepare", files_total: files.length });
              }
              for (let i = 1; i <= 2; i++) {
                await emit("svn-progress", { op: "commit", line: "", files_done: i, phase: "transmit", files_total: files.length });
              }
            })();
            return never();
          }
          if (baseName === "commit-out-of-date") {
            throw err("out_of_date", `svn: E155011: File out of date: '/trunk/${fx.F_RATE}'`, { code: "E155011" });
          }
          const gone = new Set<string>(a.files);
          state.status = state.status.filter((x) => !gone.has(x.path));
          state.revision += 1;
          return { revision: state.revision };
        }
        case "svn_log":
          if (baseName === "history-loading-more" && a.before) return never();
          return filterLog(a);
        case "svn_incoming_log":
          return state.incoming ? fx.incomingLog : [];
        case "svn_blame":
          return fx.blame;
        case "svn_revision_files":
          return fx.revisionFiles(Number(a.revision));
        default: {
          const n = a.path === fx.workspaces[0].path ? state.incoming : (fx.incomingByPath[a.path] ?? 0);
          return { base: state.revision, head: state.revision + n, count: n };
        }
      }
    }
    case "svn_message_history":
      return fx.messageHistory;
    case "svn_checkout":
      return fakeCheckout(a.dest, a.url);
    case "svn_cancel":
      state.cancelRequested = true;
      return null;
    case "svn_auth_list":
      return [...state.accounts];
    case "svn_auth_remove":
      state.accounts = state.accounts.filter((x) => !(x.realm === a.realm && x.username === a.username));
      return null;
    case "svn_trust_cert":
      state.certTrusted = true;
      return null;
    default:
      return null;
  }
}

const COMMIT_MESSAGE =
  "调整跨境渠道清分费率配置并补充退款额度校验\n\n1. 更新渠道费率对照表中的跨境阶梯费率字段\n2. 清分规则服务按渠道类型解析默认容差\n3. 新增退款额度校验器与账单映射查询语句";
const COMMIT_SCENARIOS = ["commit", "commit-submitting", "commit-submitting-small", "commit-success", "commit-out-of-date", "commit-history"];

export function installMock() {
  // ?still=1 (screenshots): skip transitions so a dialog or toast is fully drawn when captured.
  if (params.get("still") === "1") {
    const css = document.createElement("style");
    // Headless virtual time never fires requestAnimationFrame, so enter transitions would stay at their first frame.
    css.textContent = "*, *::before, *::after { transition: none !important; } [class*='-enter-from'] { opacity: 1 !important; transform: none !important; }";
    document.head.appendChild(css);
  }
  localStorage.setItem("opensvn.theme", state.theme);
  const draftKey = `opensvn.draft.${fx.workspaces[0].path}`;
  if (COMMIT_SCENARIOS.includes(baseName) && baseName !== "commit-history") localStorage.setItem(draftKey, COMMIT_MESSAGE);
  else localStorage.removeItem(draftKey);
  if (scenarioName === "welcome" || scenarioName === "welcome-small" || scenarioName.startsWith("setup-")) {
    localStorage.removeItem("opensvn.currentWc");
  } else {
    localStorage.setItem("opensvn.currentWc", fx.workspaces[0].path);
  }
  // Fake preload bridge, only when the real one (Electron) is absent.
  if (!window.opensvn) {
    window.opensvn = {
      invoke: async (cmd, payload) => {
        try {
          return { ok: await handler(cmd, payload) };
        } catch (e) {
          return { err: e };
        }
      },
      on: (event, cb) => {
        const set = listeners.get(event) ?? new Set();
        set.add(cb);
        listeners.set(event, set);
        return () => set.delete(cb);
      },
      openDialog: async () => "/Users/linzhiyuan/Workspace",
    };
  }
}

async function waitFor(cond: () => unknown, ms = 4000) {
  for (let i = 0; i < ms / 20 && !cond(); i++) await sleep(20);
}

/** Scenarios of the workspace, commit and history pages. */
async function runPageScenario(router: Router) {
  const path = fx.workspaces[0].path;
  const wc = useWcStore();
  const view = useWsViewStore();
  const cs = useCommitStore();
  const hs = useHistoryStore();
  const loaded = () => waitFor(() => wc.snap(path) || wc.errors[path]);
  const clickSubmit = async () => {
    await waitFor(() => document.querySelector(".c-foot .btn.primary:not(.dis)"));
    (document.querySelector(".c-foot .btn.primary") as HTMLElement | null)?.click();
  };
  switch (baseName) {
    case "ws-refreshing":
      await loaded();
      state.frozen = true;
      void wc.refresh(path);
      break;
    case "ws-updating":
      await loaded();
      void wc.runUpdate(path);
      break;
    case "ws-updated-conflict":
      await loaded();
      await wc.runUpdate(path);
      break;
    case "ws-revert-confirm":
      await loaded();
      view.selected = [fx.F_CLEARING, fx.F_RATE];
      view.focus = fx.F_CLEARING;
      view.confirm = { kind: "revert", files: [fx.F_CLEARING, fx.F_RATE], busy: false };
      break;
    case "ws-delete-confirm":
      await loaded();
      view.selected = [fx.F_UNTRACKED, fx.F_UNTRACKED2];
      view.focus = fx.F_UNTRACKED;
      view.confirm = { kind: "delete", files: [fx.F_UNTRACKED, fx.F_UNTRACKED2], busy: false };
      break;
    case "ws-binary":
    case "ws-too-large": {
      await loaded();
      const f = baseName === "ws-binary" ? fx.F_PNG : fx.F_BIG;
      view.selected = [f];
      view.focus = f;
      break;
    }
    case "commit":
    case "commit-history":
    case "commit-submitting":
    case "commit-submitting-small":
    case "commit-success":
    case "commit-out-of-date":
      await router.replace("/commit");
      await loaded();
      cs.focus = fx.F_RATE;
      if (baseName === "commit-history") {
        await waitFor(() => document.querySelector(".hist-btn:not(.dis)"));
        (document.querySelector(".hist-btn") as HTMLElement | null)?.click();
      } else if (baseName === "commit-success") {
        await sleep(4000);
        await clickSubmit();
      } else if (baseName !== "commit") await clickSubmit();
      break;
    case "history":
    case "history-dark":
      hs.mode = "blame";
      await router.replace("/history");
      break;
    case "history-diff":
      hs.mode = "diff";
      await router.replace("/history");
      break;
    case "history-loading-more":
      hs.selected = 4796;
      await router.replace("/history");
      await waitFor(() => document.querySelector(".h-left .lrow"));
      await sleep(200);
      document.querySelector(".h-left")?.scrollTo({ top: 1e6 });
      break;
    case "history-empty":
      hs.search = "refund_export";
      hs.author = "林致远";
      hs.days = 7;
      await router.replace("/history");
      break;
    case "history-incoming":
      await router.replace({ name: "history", query: { incoming: "1" } });
      break;
    case "history-path":
    case "history-path-small":
      hs.mode = "diff";
      await router.replace({ name: "history", query: { path: fx.F_CLEARING } });
      break;
    case "history-path-long":
      hs.mode = "diff";
      await router.replace({ name: "history", query: { path: fx.F_CONFLICT } });
      break;
    case "ws-context-menu": {
      await loaded();
      await waitFor(() => document.querySelector(".frow"));
      await sleep(100);
      const row = [...document.querySelectorAll(".frow")].find((r) => r.textContent?.includes("SettlementBillMapper")) as HTMLElement | undefined;
      if (row) {
        const r = row.getBoundingClientRect();
        row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 320, clientY: r.top + 15 }));
      }
      break;
    }
  }
}

/** Boot the app like production, then put the UI into the scenario's state. */
export async function runScenario(router: Router) {
  if (scenarioName.startsWith("settings")) await router.replace("/settings");
  await boot(router);
  await runPageScenario(router);
  if (baseName === "settings-account-remove-confirm") {
    await waitFor(() => document.querySelector(".acc-clear"));
    (document.querySelector(".acc-clear") as HTMLElement | null)?.click();
  }
  const ui = useUiStore();
  switch (scenarioName) {
    case "setup-installing":
    case "setup-install-failed":
      void useSvnStore().startInstall();
      break;
    case "checkout":
      ui.openCheckout();
      ui.checkout.url = "svn://repo.internal/commerce/order-gateway/trunk";
      ui.checkout.dest = "/Users/linzhiyuan/Workspace/order-gateway";
      break;
    case "checkout-progress":
      ui.openCheckout();
      ui.checkout.url = "svn://repo.internal/commerce/order-gateway/trunk";
      ui.checkout.dest = "/Users/linzhiyuan/Workspace/order-gateway";
      ui.checkout.phase = "running";
      ui.checkout.filesDone = 148;
      ui.checkout.currentFile = "src/modules/gateway/router/ChannelDispatchController.java";
      break;
    case "login":
    case "cert": {
      const path = fx.workspaces[0].path;
      void runWithAuth((c) => svnUpdate(path, c)).catch(() => undefined);
      for (let i = 0; i < 100 && !ui.auth.open && !ui.cert.open; i++) await sleep(20);
      await sleep(30);
      if (scenarioName === "login") {
        ui.auth.username = "linzhiyuan";
        ui.auth.password = "••••••••••••";
        document.getElementById("auth-pass")?.focus();
      }
      break;
    }
  }
}
