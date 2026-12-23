// Demo mode (npm run dev:mock): a fake `window.opensvn` answers every backend command with sample data.
// Only imported when import.meta.env.MODE === "mock"; never part of the production bundle.
import "./visualClock";
import type { Router } from "vue-router";
import pkg from "../../package.json";
import { boot } from "../boot";
import { runWithAuth } from "../api/runWithAuth";
import { svnUpdate } from "../api/svn";
import type { AppSettings, CommandError, ConflictDetail, DiffFile, SavedAccount, SvnDetection, SvnLogEntry, SvnStatus, ThemeMode, WorkspaceEntry } from "../api/types";
import { useWorkspaceStore } from "../stores/workspace";
import { useCommitStore } from "../stores/commit";
import { usePodStore } from "../stores/pod";
import { useHistoryStore } from "../stores/history";
import { useSvnStore } from "../stores/svn";
import { useUiStore } from "../stores/ui";
import { useWcStore } from "../stores/wc";
import { useWsViewStore } from "../stores/wsView";
import { useClStore } from "../stores/changelist";
import { useStashStore } from "../stores/stash";
import { useFilesStore } from "../stores/files";
import { useConflictStore } from "../stores/conflict";
import * as cfd from "./conflictData";
import * as fx from "./fixtures";
import * as snapData from "./snapshotData";
import * as stashData from "./stashData";
import { setTmClock } from "../components/timemachine/tmUtil";
import { useTmStore } from "../stores/timemachine";
import { plat } from "../utils/conflict";
import { auInit, createUpdateMock } from "./updateMock";
import { isPrecommit, precommitDiff, precommitFindings, precommitStatus } from "./precommitData";
import { createNotifyMock } from "./notifyMock";
import { scenarios } from "./scenarios";
import * as cld from "./clData";
import * as brd from "./branchData";
import { serverMock } from "./serverData";
import { peopleMock } from "./peopleMock";
import { dumpMock } from "./dumpData";
import { bulkMock } from "./bulkData";
import { filesMock } from "./filesData";
import { runServerScenario } from "./serverScenarios";
import { AC_CLEAN, runAcScenario } from "./acScenarios";
import { createLangMock } from "./langMock";
import { dpMock, dpReset, dpStatus, isDp, type DpEnv } from "./dpData";
import { runDpScenario } from "./dpScenarios";
import { rbMock, rbReset } from "./rbData";
import { ahMock, ahReset, ahSetSsh, ahSsh } from "./ahData";
import { runAhScenario } from "./ahScenarios";
import { exMock, exPlatform, exReset, exSetSettings, exSettings, exStatus, isEx } from "./exData";
import { runExScenario } from "./exScenarios";
import * as upf from "./upfData";
import { runUpfScenario } from "./upfScenarios";
import { runXfScenario } from "./xfScenarios";
import { runRbScenario } from "./rbScenarios";
import { runAuScenario } from "./auScenarios";
import { useBranchStore } from "../stores/branch";
import { useMergeStore } from "../stores/merge";

export { scenarios } from "./scenarios";

const params = new URLSearchParams(window.location.search);
/** The version the demo shows. Screenshot mode (?visual=1) pins it, so a version bump does not change every screenshot (the sidebar shows it). */
const APP_VERSION = params.get("visual") === "1" ? "2.7.1" : pkg.version;
const scenarioName = params.get("scenario") ?? "workspace";
const info = scenarios.find((s) => s.name === scenarioName);
/** Window-size and theme variants share the behavior of the base scenario. */
const baseName = (() => {
  const stripped = scenarioName.replace(/-(dark|small)$/, "");
  return stripped !== scenarioName && scenarios.some((x) => x.name === stripped) ? stripped : scenarioName;
})();
exReset(baseName);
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
    case "set2-setup-manual-bad":
    case "set2-setup-done":
    case "setup-brew":
    case "setup-brew-dark":
    case "setup-installing":
    case "setup-install-failed":
      return notFound({ has_brew: true, brew_path: "/opt/homebrew/bin/brew", install_hint: { method: "brew", command: "brew install subversion", url: null, note: "" } });
    case "setup-no-brew":
      return notFound({ install_hint: { method: "homebrew_missing", command: null, url: null, note: "" } });
    case "setup-linux":
      return notFound({ os: "linux", linux_distro: "ubuntu", install_hint: { method: "linux_command", command: "sudo apt install subversion", url: null, note: "" } });
    case "set2-setup-win-again":
    case "setup-windows":
      return notFound({
        os: "windows",
        // The backend gives no expected path for Windows, so the screen shows no path row.
        install_hint: { method: "windows_tortoise", command: null, url: "https://sliksvn.com/download/", note: "" },
      });
    case "setup-too-old":
      return { kind: "too_old", path: "/usr/bin/svn", version: "1.7.22" };
    default:
      return FOUND;
  }
}

/** Conflicts already resolved when a conflict board starts (the boards run from 0 / 5 to 5 / 5). */
function resolvedFor(name: string): string[] {
  const [h, r, d, t] = [cfd.CF_HANDLER, cfd.CF_RATE, cfd.CF_DIR, cfd.CF_TREE];
  switch (name) {
    case "conflict-single":
      return [h];
    case "conflict-prop":
      return [h, r];
    case "conflict-tree":
    case "conflict-tree-confirm":
    case "conflict-tree-small":
    case "tm-cf-tree":
    case "tm-cf-tree-snapfail":
      return [h, r, d];
    case "conflict-binary":
    case "tm-cf-bin":
      return [h, r, d, t];
    case "conflict-done":
      return cfd.CF_ALL;
    default:
      return [];
  }
}
const isConflictBoard = (name: string) => name.startsWith("conflict-") || name.startsWith("cf2-") || name.startsWith("tm-cf") || name === "tm-undo-conflict-whole" || name === "commit-conflict-link";

/** "cf2-many": the handler file with 11 conflict blocks (the design's progress and collapsed-block states). */
function manyBlocks(): ConflictDetail {
  const base = cfd.conflictDetail(cfd.CF_HANDLER)!;
  const proto = base.blocks;
  return {
    ...base,
    blocks: Array.from({ length: 11 }, (_, i) => {
      const b = proto[i % proto.length];
      const start = 40 + i * 18;
      return { ...b, index: i, start_line: start, end_line: start + 9 };
    }),
  };
}

const BR_CLEAN = ["sw-confirm-clean", "mg-loading", "mg-preview-loading", "mg-panel", "mg-pick", "mg-sync", "mg-preview", "mg-running", "mg-done", "mg-conflict", "mg-undo-confirm", "mg-blocked-mixed", "ci-merge", "ci-rej-authz", "ci-rej-hook", "ci-rej-start", "ci-rej-fault", "hp-branch", "hp-pick"];
function initialStatus(name: string): SvnStatus[] {
  if (upf.isUpf(name)) return upf.upfStatus();
  if (isEx(name)) return [...exStatus(), ...fx.statusFirst.filter((x) => x.status !== "modified")];
  if (isDp(name)) return dpStatus(name.replace(/-(dark|small)$/, ""));
  if (BR_CLEAN.includes(name) || AC_CLEAN.includes(name.replace(/-(dark|small)$/, ""))) return [];
  if (name.startsWith("sv-") && name !== "sv-settings") return cld.clStatus("cl-groups");
  if (cld.isClBoard(name)) return cld.clStatus(name);
  if (isConflictBoard(name)) return cfd.conflictStatus(resolvedFor(name));
  if (isPrecommit(name)) return precommitStatus(name);
  const base = [...fx.statusFirst];
  const plain = (path: string, status: string): SvnStatus => ({ path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] });
  switch (name) {
    case "ws-clean":
    case "cm2-clean":
    case "sw-confirm-clean":
    case "sw-confirm-tag-clean":
    case "mg-panel":
    case "mg-pick":
    case "mg-preview":
    case "mg-running":
    case "mg-done":
    case "mg-conflict":
    case "mg-undo-confirm":
    case "mg-blocked-mixed":
    case "ci-merge":
    case "ci-rej-authz":
    case "ci-rej-hook":
    case "ci-rej-start":
    case "ci-rej-fault":
    case "hp-branch":
    case "hp-pick":
      return [];
    case "cm2-nothing":
      return base.filter((x) => x.status !== "modified" && x.status !== "added");
    case "commit-success":
      return base.filter((x) => x.status === "modified" || x.status === "added");
    case "ws-binary":
      return [...base, plain(fx.F_PNG, "modified")];
    case "ws-too-large":
      return [...base, plain(fx.F_BIG, "modified")];
    case "ws-delete-confirm":
    case "tm-delete-confirm":
    case "tm-delete-snapfail":
    case "tm-undo-delete":
      return [...base, plain(fx.F_UNTRACKED2, "unversioned")];
    case "tm-delete-50mb":
    case "tm-undo-50mb":
      return [...base, plain(fx.F_UNTRACKED2, "unversioned"), { ...plain("tmp/settle-dump-1219.hprof", "unversioned"), size: 134_217_728 } as SvnStatus];
    case "ws2-500": {
      const many: SvnStatus[] = [];
      for (let i = 0; i < 400; i++) many.push(plain(`src/modules/settlement/generated/GeneratedFile${String(i).padStart(3, "0")}.java`, "modified"));
      for (let i = 0; i < 93; i++) many.push(plain(`build/output/classes/chunk${String(i).padStart(3, "0")}.class`, "unversioned"));
      return [...base, ...many];
    }
    case "ws-props":
    case "ws-props-mixed":
      return [{ ...plain(".", "normal"), prop_status: "modified" }, ...base.map((x) => (x.path === fx.F_MAPPER ? { ...x, prop_status: "modified" } : x))];
    default:
      return base;
  }
}

const SAVED_ACCOUNTS: SavedAccount[] = [
  { realm: "<https://svn.internal.example.com:8443> Commerce Subversion", server: "https://svn.internal.example.com:8443", username: "linzhiyuan", password_cache: "keychain" },
  { realm: "<svn://repo.internal:3690> 5c1e0a9e-2b47-4f3a-9d5e-8a7f1b6c3d20", server: "svn://repo.internal:3690", username: "林致远", password_cache: "keychain" },
  { realm: "<https://svn.partner.example.org:443> Partner Repository", server: "https://svn.partner.example.org:443", username: "zhiyuan.lin", password_cache: "simple" },
];

dpReset(baseName);
rbReset(baseName);
ahReset(baseName);
const state = {
  accounts: (baseName === "settings-accounts-empty" || baseName === "settings" || scenarioName === "login" || scenarioName === "login-repo" || scenarioName === "login-add" || scenarioName === "login-checkout" ? [] : [...SAVED_ACCOUNTS]) as SavedAccount[],
  detection: detectionFor(scenarioName),
  status: initialStatus(baseName),
  pinned: (baseName.startsWith("up-pinned") || baseName === "up-latest" ? 4815 : null) as number | null,
  revision: upf.isUpf(baseName) ? upf.BASE : baseName.startsWith("up-pinned") || baseName === "up-latest" ? 4815 : baseName === "ws-clean" || baseName === "commit-success" || isConflictBoard(baseName) ? 4824 : 4821,
  incoming: upf.isUpf(baseName) ? 5 : baseName.startsWith("up-pinned") || baseName === "up-latest" ? 9 : baseName === "ws-clean" || baseName === "commit-success" || isConflictBoard(baseName) ? 0 : 3,
  /** Files kept as the local version by an update with choices (update preview). */
  kept: [] as string[],
  /** Look for files both sides changed before an update. */
  updatePreflight: true,
  /** The first save of "conflict-save-failed" fails, a retry works. */
  saveFailures: baseName === "conflict-save-failed" ? 1 : 0,
  frozen: baseName === "ws-loading",
  cleaned: false,
  workspaces: (scenarioName === "welcome" || scenarioName === "welcome-small" || scenarioName.startsWith("setup-") || scenarioName.startsWith("set2-welcome") || scenarioName.startsWith("set2-setup") || scenarioName.startsWith("set2-checkout")
    ? []
    : [...fx.workspaces]) as WorkspaceEntry[],
  theme: themeParam,
  svnPath: null as string | null,
  retentionDays: 14 as AppSettings["snapshot_retention_days"],
  quotaMb: 500 as AppSettings["snapshot_quota_mb"],
  autoRefresh: true,
  diffOptions: { ignore_space: false, ignore_eol: false } as { ignore_space: boolean; ignore_eol: boolean },
  extTools: { diff_tool: baseName.startsWith("dp-ex-set") || baseName === "dp-ex-fail" || baseName.startsWith("dp-cf") ? "kaleidoscope" : "none", merge_tool: "same", custom_diff: "", custom_merge: "" } as AppSettings["ext_tools"],
  snapshots: (baseName === "tm-empty" ? [] : snapData.sampleSnapshots(baseName === "tm-unsaved")) as snapData.MockSnapshot[],
  /** Empty change groups (kept by OpenSvn only). */
  emptyGroups: cld.clEmpty(baseName),
  stashes: (baseName === "tm-empty" || !cld.clStashes(baseName) ? [] : stashData.sampleStashes()) as stashData.MockStash[],
  /** Statuses taken out of the list by a stash, put back when it is applied. */
  stashTaken: {} as Record<string, SvnStatus[]>,
  /** Statuses taken out of the list by a revert / delete, put back when the snapshot is restored. */
  removed: {} as Record<string, SvnStatus[]>,
  authOk: scenarioName !== "login" && scenarioName !== "login-saved",
  certTrusted: scenarioName !== "cert",
  cancelRequested: false,
};

const notifyDemo = createNotifyMock(() => state.workspaces);
const listeners = new Map<string, Set<(payload: unknown) => void>>();
async function emit(event: string, payload: unknown) {
  await Promise.resolve();
  for (const cb of listeners.get(event) ?? []) cb(payload);
}

/** ?scenario=live: every 5 seconds one file changes behind the app's back and a `wc-status-delta` arrives. */
let liveTimer: number | undefined;
let liveTick = 0;
function startLive(wcPath: string) {
  if (baseName !== "live" || liveTimer !== undefined || wcPath !== fx.workspaces[0].path) return;
  liveTimer = window.setInterval(() => {
    const file = [fx.F_MAPPER, fx.F_UNTRACKED][liveTick % 2];
    const round = Math.floor(liveTick / 2);
    liveTick++;
    const at = state.status.findIndex((x) => x.path === file);
    // Odd rounds put the file back to clean; even rounds change it again.
    if (at >= 0 && round % 2 === 1) {
      state.status.splice(at, 1);
      void emit("wc-status-delta", { path: wcPath, upsert: [], remove: [file], full: false });
    } else if (at < 0) {
      const item = fx.statusFirst.find((x) => x.path === file);
      if (item) {
        state.status.push(item);
        void emit("wc-status-delta", { path: wcPath, upsert: [item], remove: [], full: false });
      }
    } else {
      void emit("wc-status-delta", { path: wcPath, upsert: [state.status[at]], remove: [], full: false });
    }
  }, 5000);
}
function stopLive() {
  window.clearInterval(liveTimer);
  liveTimer = undefined;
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
  if (revision == null && (baseName === "ws-props" || baseName === "ws-props-mixed")) {
    if (file === ".") {
      return {
        ...fx.diffBinary,
        binary: false,
        path: ".",
        props: [
          { name: "svn:ignore", action: "modified", old: "build\n*.log", new: "build\n*.log\n.idea\nnode_modules" },
          { name: "svn:keywords", action: "deleted", old: "Id", new: null },
        ],
      };
    }
    if (file === fx.F_MAPPER) {
      return { ...fx.genDiff(file, 12, 4), props: [{ name: "svn:eol-style", action: "added", old: null, new: "native" }] };
    }
  }
  if (revision != null) {
    if (file === fx.F_PNG) return { ...fx.diffBinary, size: 49152, base_size: 47104 };
    if (file === fx.F_CLEARING) return fx.diffRevClearing;
    if (file === fx.F_EXPORTER) return fx.diffRevExporter;
    if (file === fx.F_RATE) return fx.diffRate;
    if (file === fx.F_CONFLICT) return { ...fx.diffConflict, path: file };
    return fx.genDiff(file, 14, 2, file.includes("/Added") || file.endsWith("Test.java"));
  }
  const pc = isPrecommit(baseName) ? precommitDiff(file, baseName) : null;
  if (pc) return pc;
  if (file === fx.F_CLEARING) return fx.diffClearingRule;
  if (file === fx.F_RATE) return fx.diffRate;
  if (file === fx.F_CONFLICT) return fx.diffConflict;
  if (file === cfd.CF_TREE) return fx.genDiff(file, 18, 4);
  if (file === fx.F_PNG) return fx.diffBinary;
  if (file === fx.F_BIG) return force ? fx.genDiff(file, 220, 140) : fx.diffTooLarge;
  if (file === fx.F_REFUND) return fx.genDiff(file, 48, 0, true);
  if (file === fx.F_MAPPER) return fx.genDiff(file, 12, 4);
  return fx.genDiff(file, 6, 2);
}

/** 历史页的两个演示版本：一个改了二进制图片，一个是从 trunk 拉出分支。 */
const BIN_REV = 4812;
const COPY_REV = 4810;
const copyEntry: SvnLogEntry = {
  revision: COPY_REV,
  author: "周明浩",
  date: "2026-12-12T17:40:00",
  message: "从 trunk 拉出 release-3.9",
  changed_paths: [{ path: "/commerce/settlement/branches/release-3.9", action: "A", kind: "dir", copyfrom_path: "/commerce/settlement/trunk", copyfrom_rev: 4808 }],
};
function revFiles(rev: number) {
  if (upf.isUpf(baseName) && upf.revisionFiles(rev)) return upf.revisionFiles(rev)!;
  if (baseName === "history-binary" && rev === BIN_REV) return [{ path: fx.F_PNG, action: "M", kind: "file" }];
  if (baseName === "history-copied" && rev === COPY_REV) return [{ path: "branches/release-3.9", action: "A", kind: "dir" }];
  return fx.revisionFiles(rev);
}

function filterLog(a: Record<string, any>): SvnLogEntry[] {
  let list = baseName === "history-copied" ? [...fx.log, copyEntry].sort((x, y) => y.revision - x.revision) : fx.log;
  // Like the real log, which starts at HEAD: what others committed since is in it too.
  list = [...notifyDemo.commitsOf(state.workspaces[0].path), ...list];
  if (typeof a.target === "string" && a.target.includes("://")) {
    // The history of another branch (target is its URL): the unmerged revisions plus two already merged ones.
    const old = [3250, 3262].map((r) => ({ revision: r, author: "高远", date: "2026-12-12T10:00:00.000000Z", message: r === 3250 ? "从 trunk 拉出分支" : "同步 trunk 的最新改动", changed_paths: [] }));
    list = [...brd.eligibleRevs, ...old].sort((x, y) => y.revision - x.revision) as SvnLogEntry[];
    a = { ...a, target: null };
  }
  if (a.author) list = list.filter((e) => e.author === a.author);
  if (a.search) {
    const q = String(a.search).toLowerCase();
    list = list.filter((e) => e.message.toLowerCase().includes(q) || e.changed_paths.some((p) => p.path.toLowerCase().includes(q)));
  }
  if (a.sinceDays) {
    const cutoff = fx.refNow().getTime() - Number(a.sinceDays) * 86400000;
    list = list.filter((e) => new Date(e.date).getTime() >= cutoff);
  }
  // 日期范围按当地日期、含首尾两天
  const dayStart = (d: string) => new Date(`${d}T00:00:00`).getTime();
  if (a.startDate) list = list.filter((e) => new Date(e.date).getTime() >= dayStart(String(a.startDate)));
  if (a.endDate) list = list.filter((e) => new Date(e.date).getTime() < dayStart(String(a.endDate)) + 86400000);
  if (a.target) list = list.filter((e) => revFiles(e.revision).some((f) => f.path === a.target));
  if (a.before) list = list.filter((e) => e.revision < Number(a.before));
  return list.slice(0, Number(a.limit ?? 50));
}

const REALM = "<https://svn.internal.example.com:8443> Commerce Subversion";
const CERT = {
  host: "svn.internal.example.com",
  subject: "svn.internal.example.com",
  fingerprint: "a4:9f:2c:7e:18:d1:0b:55:6a:3f:c2:81:94:e0:17:4b:d3:20:8c:6e",
  fingerprint_algo: "SHA-1",
  valid_from: "2026-01-01",
  valid_until: "2028-01-01",
  issuer: "Commerce Tech Internal Root Authority",
  failures: ["unknown-ca"],
};

/** Mark a conflicted item as resolved in the fake working copy. */
function resolveMock(file: string, treeChoice?: string): null {
  state.status = state.status.flatMap((x): SvnStatus[] => {
    if (x.path !== file) return [x];
    if (treeChoice === "accept_delete") return [];
    if (x.conflict_kind === "tree") return [{ ...x, status: "added", status_code: "added", history: true, conflict_kind: null, conflict_kinds: [] }];
    if (x.conflict_kind === "property") return [{ ...x, status: "normal", status_code: "normal", prop_status: "modified", conflict_kind: null, conflict_kinds: [], conflict_files: [] }];
    return [{ ...x, status: "modified", status_code: "modified", conflict_kind: null, conflict_kinds: [], conflict_files: [] }];
  });
  return null;
}

let detectCalls = 0;

const SNAP_FAIL = "ENOSPC: no space left on device, write '~/Library/Application Support/OpenSvn/snapshots/settle/1430.tar'";
const sizeOfStatus = (x: SvnStatus) => (x as SvnStatus & { size?: number }).size ?? 12_000;
/** Save a snapshot of the given status entries the way the backend would; null when skipped. Throws snapshot_failed in the "snapfail" scenarios. */
function takeSnapshot(kind: "revert" | "delete_unversioned" | "conflict" | "tree_conflict", title: string, paths: string[], skip: boolean): string | null {
  if (skip) return null;
  if (baseName.includes("snapfail")) throw err("snapshot_failed", SNAP_FAIL);
  const items = state.status.filter((x) => paths.includes(x.path));
  if (!items.length) return null;
  const unt = kind === "delete_unversioned";
  const snap = snapData.newSnapshot(
    kind,
    title,
    items.map((x) => ({
      path: x.path,
      status: unt ? "unversioned" : kind === "conflict" || kind === "tree_conflict" ? "conflicted" : x.status,
      size: sizeOfStatus(x),
      stored: sizeOfStatus(x) <= 50 * 1024 * 1024,
      exists_now: kind === "revert" || kind === "conflict",
      action: kind === "conflict" || kind === "tree_conflict" ? "write_mine" : undefined,
    })),
    { base_rev: state.revision },
  );
  if (snap.files.every((f) => !f.stored)) return null;
  state.snapshots = [snap, ...state.snapshots];
  state.removed[snap.id] = items;
  return snap.id;
}

/** Loading boards: the commands that never answer, so the skeleton stays on screen (the loaded counterpart is the same board without "-loading"). */
const HOLD: Record<string, string[]> = {
  "files-loading": ["wc_list_dir"],
  "diff-loading": ["svn_diff"],
  "commit-loading": ["svn_status"],
  "history-loading": ["svn_log"],
  "history-blame-loading": ["svn_blame"],
  "conflict-loading": ["svn_status"],
  "conflict-detail-loading": ["svn_conflict_detail"],
  "settings-loading": ["svn_auth_list"],
  "tm-loading": ["snapshot_list"],
  "tm-preview-loading": ["snapshot_preview"],
  "stash-loading": ["stash_list"],
  "stash-preview-loading": ["stash_preview"],
  "mg-loading": ["merge_eligible"],
  "mg-preview-loading": ["merge_preview"],
  "srv-loading": ["server_status"],
  "srv-repo-loading": ["repo_admin_info"],
  "srv-acl-loading": ["authz_get", "users_list"],
  "srv-hook-loading": ["hook_status", "hook_files", "hook_forms_get"],
  "srv-bak-loading": ["backup_list"],
  "cmp-loading": ["svn_compare"],
  "rl-checking": ["svn_relocate_check"],
};

const LOGIN_REPO_DELAY: Record<string, number> = { repo_info: 100, repo_list: 200, repo_log: 300, repo_props: 1500 };

function handler(cmd: string, payload: unknown): unknown {
  const a = (payload ?? {}) as Record<string, any>;
  if (HOLD[baseName]?.includes(cmd)) return never();
  const ex = exMock(cmd, a, { scenario: baseName, err });
  if (ex !== undefined) return ex;
  const ah = ahMock(cmd, a, { scenario: baseName, sleep, never, emit: (e, p) => emit(e, p), err, workspacePath: fx.workspaces[0].path });
  if (ah !== undefined) return ah;
  const bulk = bulkMock(cmd, a);
  if (bulk !== undefined) return bulk;
  const people = peopleMock(cmd, a, (e, p) => emit(e, p));
  if (people !== undefined) return people;
  const dumped = dumpMock(cmd, a, (e, p) => void emit(e, p));
  if (dumped !== undefined) return dumped;
  const server = serverMock(cmd, a);
  if (server !== undefined) return server;
  const files = filesMock(cmd, a);
  if (files !== undefined) return files;
  const dpEnv: DpEnv = {
    scenario: baseName,
    get status() {
      return state.status;
    },
    snapshots: state.snapshots,
    revision: state.revision,
    emit: (e, p) => void emit(e, p),
    err,
    sleep,
    never,
  };
  const dpOut = dpMock(cmd, a, dpEnv);
  if (dpOut !== undefined) return dpOut;
  const rbEnv = { scenario: baseName, sleep, never, emit: (e: string, p: unknown) => emit(e, p), workspacePath: fx.workspaces[0].path };
  // login-repo: the repository browser behind a login. Checked on every request, and the answers arrive at different times.
  const loginDelay = scenarioName === "login-repo" ? LOGIN_REPO_DELAY[cmd] : undefined;
  if (loginDelay !== undefined) {
    return sleep(loginDelay).then(() => {
      if ((a.credentials as { password?: string } | null)?.password !== "demo-password") throw err("auth_required", "需要认证", { realm: REALM });
      return rbMock(cmd, a, rbEnv);
    });
  }
  // login-add: only the address typed into 「添加仓库」 wants a login, so the dialog opens on top of that one.
  if (scenarioName === "login-add" && String(a.url).includes("/secure-repo") && (cmd === "repo_info" || cmd === "repo_bookmark_add")) {
    if ((a.credentials as { password?: string } | null)?.password !== "demo-password") throw err("auth_required", "需要认证", { realm: REALM });
    if (cmd === "repo_info") return { url: a.url };
    return { bookmark: { id: a.url, url: a.url, start: "", start_url: a.url, name: a.name || "secure-repo", source: "manual", hidden: false, uuid: "x", workspaces: [] }, existed: false };
  }
  // login-checkout: the server wants a login for a checkout.
  if (scenarioName === "login-checkout" && cmd.startsWith("svn_checkout") && (a.credentials as { password?: string } | null)?.password !== "demo-password") throw err("auth_required", "需要认证", { realm: REALM });
  const rbOut = rbMock(cmd, a, rbEnv);
  if (rbOut !== undefined) return rbOut;
  switch (cmd) {
    case "svn_detect":
      if (scenarioName === "set2-settings-detecting" && detectCalls++ > 0) return never();
      return scenarioName === "setup-checking" ? never() : state.detection;
    case "svn_set_custom_path":
      if (scenarioName === "set2-setup-manual-bad") throw err("other", "SmartSVN: unrecognized option --version");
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
      return { version: APP_VERSION, svn: state.detection, platform: exPlatform(baseName) ?? "macos", vibrancy: !WITHOUT_VIBRANCY };
    case "settings_get":
    case "settings_set": {
      if (cmd === "settings_set") {
        Object.assign(state, a.patch?.theme ? { theme: a.patch.theme } : {});
        if (a.patch?.snapshot_retention_days) state.retentionDays = a.patch.snapshot_retention_days;
        if (a.patch?.snapshot_quota_mb) state.quotaMb = a.patch.snapshot_quota_mb;
        if (typeof a.patch?.auto_refresh === "boolean") state.autoRefresh = a.patch.auto_refresh;
        if (typeof a.patch?.update_preflight === "boolean") state.updatePreflight = a.patch.update_preflight;
        if (a.patch?.diff_options) state.diffOptions = { ...state.diffOptions, ...a.patch.diff_options };
        if (a.patch?.ext_tools) state.extTools = { ...state.extTools, ...a.patch.ext_tools };
        if (a.patch?.ssh_program) ahSetSsh(a.patch.ssh_program);
        exSetSettings(a.patch ?? {});
      }
      return {
        theme: state.theme,
        svn_path: state.svnPath,
        snapshot_retention_days: state.retentionDays,
        snapshot_quota_mb: state.quotaMb,
        auto_refresh: state.autoRefresh,
        update_preflight: state.updatePreflight,
        diff_options: state.diffOptions,
        ext_tools: state.extTools,
        ssh_program: ahSsh(),
        ...exSettings(),
      } satisfies AppSettings;
    }
    case "snapshot_list":
      return state.snapshots.map(snapData.summaryOf);
    case "snapshot_detail": {
      const found = state.snapshots.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      return found;
    }
    case "snapshot_preview": {
      const found = state.snapshots.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      try {
        return snapData.previewOf(found, String(a.file), a.mode);
      } catch (e) {
        throw err("other", (e as { message: string }).message);
      }
    }
    case "snapshot_restore": {
      const found = state.snapshots.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      return (async () => {
        await sleep(baseName === "tm-restoring" ? 60_000 : 200);
        if (baseName === "tm-failed") throw err("locked", "svn: E155004: Run 'svn cleanup' to remove locks (type 'svn help cleanup' for details)\nsvn: E155004: Working copy '/Users/linzhiyuan/work/settle-center' locked.", { code: "E155004" });
        const r = snapData.restoreOf(found, a.files ?? [], a.choices ?? {});
        if (baseName === "tm-partial") {
          const last = r.files[r.files.length - 1];
          last.status = "failed";
          last.message = "EBUSY: resource busy or locked, open '/Users/linzhiyuan/work/settle-center/pom.xml'";
          r.restored -= 1;
          r.failed += 1;
        }
        const back = (state.removed[found.id] ?? []).filter((x) => r.files.some((f) => f.path === x.path && f.status === "restored"));
        if (back.length) state.status = [...state.status.filter((x) => !back.some((b) => b.path === x.path)), ...back];
        return r;
      })();
    }
    case "snapshot_undo_update": {
      const found = state.snapshots.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      // conflicts this update left are undone with it; only older ones block
      const own = new Set([...found.paths, ...(found.update?.conflicts ?? [])]);
      const older = state.status.filter((x) => (x.conflict_kinds?.length ?? 0) > 0 && !own.has(x.path));
      if (older.length) {
        throw err("has_conflicts", `工作副本里有 ${older.length} 个更早的冲突还没解决，解决后才能撤销更新`);
      }
      return (async () => {
        await sleep(baseName === "tm-upd-running" ? 60_000 : 200);
        if (baseName === "tm-upd-failed") throw err("other", "svn: E170013: Unable to connect to a repository at URL 'https://svn.yunhe-tech.cn/repos/settle-center/trunk'\nsvn: E670008: nodename nor servname provided, or not known");
        state.revision = found.update?.from_rev ?? state.revision;
        if (upf.isUpf(baseName)) {
          state.status = upf.upfStatus();
          state.incoming = 5;
          state.kept = [];
        }
        found.undone = true;
        found.undoable = false;
        return snapData.undoOf(found);
      })();
    }
    case "snapshot_delete":
      state.snapshots = state.snapshots.filter((x) => x.id !== a.id);
      return null;
    case "changelist_list":
      return stashData.groupList(state.status, state.emptyGroups);
    case "changelist_create":
      return stashData.createGroup(state.status, state.emptyGroups, a.name);
    case "changelist_add":
      return stashData.addToGroup(state.status, state.emptyGroups, a.name, a.files);
    case "changelist_remove": {
      const removed: string[] = [];
      const groups: string[] = [];
      for (const x of state.status) {
        if (a.files.includes(x.path) && x.changelist) {
          groups.push(x.changelist);
          x.changelist = null;
          removed.push(x.path);
        }
      }
      stashData.keepIfEmpty(state.status, state.emptyGroups, groups);
      return { removed };
    }
    case "changelist_rename":
      return stashData.renameGroup(state.status, state.emptyGroups, a.old, a.new);
    case "changelist_delete":
      return stashData.deleteGroup(state.status, state.emptyGroups, a.name);
    case "stash_list":
      return state.stashes.map(stashData.summaryOf);
    case "stash_detail": {
      const found = state.stashes.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      return stashData.detailOf(found, state.status);
    }
    case "stash_preview": {
      const found = state.stashes.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      try {
        return stashData.previewOf(found, String(a.file), a.mode ?? "then");
      } catch (e) {
        throw err("other", (e as { message: string }).message);
      }
    }
    case "stash_save": {
      if (baseName.includes("snapfail") || baseName === "st-dialog-fail") throw err("snapshot_failed", SNAP_FAIL);
      const saved = stashData.saveStash(state.status, state.emptyGroups, `st${Date.now()}`, a.name, a.files, a.includeUntracked === true, state.revision);
      state.stashes = [saved.stash, ...state.stashes];
      state.stashTaken[saved.stash.id] = saved.taken;
      return saved.result;
    }
    case "stash_apply": {
      const found = state.stashes.find((x) => x.id === a.id);
      if (!found) throw err("other", "找不到这条快照，可能已经被清理");
      if (baseName === "st-restoring") return never();
      if (baseName === "st-failed") throw err("locked", "svn: E155004: Run 'svn cleanup' to remove locks (type 'svn help cleanup' for details)\nsvn: E155004: '/Users/linzhiyuan/Workspace/settlement/src/main/resources/application-prod.yml' is already locked.");
      const r = stashData.applyStash(found, state.status, state.emptyGroups, state.stashTaken[found.id] ?? [], a.files ?? [], a.choices ?? {}, a.drop === true);
      if (r.dropped) state.stashes = state.stashes.filter((x) => x.id !== found.id);
      return r;
    }
    case "stash_delete":
      state.stashes = state.stashes.filter((x) => x.id !== a.id);
      return null;
    case "snapshot_clear_all": {
      const usage = snapData.usageOf(state.snapshots);
      state.snapshots = [];
      return { removed: usage.total_count, freed_bytes: usage.total_bytes };
    }
    case "snapshot_usage":
      return snapData.usageOf(state.snapshots, state.stashes);
    case "workspace_list":
      if (scenarioName === "wc-trash-missing") return state.workspaces.map((w, i) => (i === 1 ? { ...w, missing: true } : w));
      return state.workspaces;
    case "workspace_add": {
      if (scenarioName === "set2-welcome-bad") throw err("not_working_copy", "不是工作副本");
      const name = String(a.path).split("/").filter(Boolean).pop() ?? "工作副本";
      const e: WorkspaceEntry = { path: a.path, name, added_at: Date.now(), url: `svn://repo.internal/commerce/${name}/trunk`, revision: 1, branch: "trunk", error: null };
      const known = fx.workspaces.find((w) => w.path === a.path);
      state.workspaces.push(known ?? e);
      return known ?? e;
    }
    case "workspace_remove":
      state.workspaces = state.workspaces.filter((w) => w.path !== a.path);
      return null;
    case "workspace_trash":
      if (scenarioName === "wc-trash-fail") throw err("other", "没有移走：废纸篓拒绝了这个文件夹（权限不够）");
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
    case "svn_status_cached":
    case "svn_status_fast":
      return null;
    case "wc_watch":
      startLive(String(a.path));
      return null;
    case "wc_unwatch":
      stopLive();
      return null;
    case "svn_info": {
      const w = state.workspaces.find((x) => x.path === a.path) ?? fx.workspaces[0];
      return { path: w.path, url: w.url, repository_root: "svn://repo.internal/commerce", revision: w.path === fx.workspaces[0].path ? state.revision : w.revision, node_kind: "dir", schedule: "normal", uuid: "5c1f0a52-7a1e-4e0b-9b52-2d7a1c0e9f01", pinned_revision: w.path === fx.workspaces[0].path ? state.pinned : null };
    }
    case "svn_diff":
      return diffFor(String(a.file), a.revision ?? null, a.force === true);
    case "svn_diff_stats":
      return (isConflictBoard(baseName) ? cfd.conflictStats : fx.diffStats).filter((d) => state.status.some((x) => x.path === d.path));
    case "svn_conflict_detail": {
      const d = baseName === "cf2-many" && a.file === cfd.CF_HANDLER ? manyBlocks() : cfd.conflictDetail(a.file);
      if (!d || !state.status.some((x) => x.path === a.file && (x.conflict_kinds?.length ?? 0) > 0)) throw err("other", `${a.file} 没有冲突`);
      return d;
    }
    case "svn_resolve_blocks":
      return (async () => {
        if (baseName === "conflict-saving") return never();
        await sleep(120);
        if (state.saveFailures > 0) {
          state.saveFailures--;
          throw err("locked", "svn: E155004: Working copy '/Users/lin/work/settlement' locked.\nsvn: E155004: Run 'svn cleanup' to remove locks (type 'svn help cleanup' for details).", { code: "E155004" });
        }
        const sid = takeSnapshot("conflict", "逐块选择后保存", [a.file], a.skipSnapshot === true);
        resolveMock(a.file);
        return { snapshot_id: sid };
      })();
    case "svn_resolve":
      return (async () => {
        await sleep(120);
        const whole = a.accept === "theirs-full" || a.accept === "base";
        const sid = whole ? takeSnapshot("conflict", a.accept === "base" ? "回到基础版本" : "整个文件用服务器的", a.files as string[], a.skipSnapshot === true) : null;
        for (const f of a.files as string[]) resolveMock(f);
        return { trashed: whole, snapshot_id: sid };
      })();
    case "svn_resolve_prop":
      return (async () => {
        await sleep(120);
        return resolveMock(a.target);
      })();
    case "svn_resolve_tree":
      return (async () => {
        await sleep(120);
        const sid = a.choice === "accept_delete" ? takeSnapshot("tree_conflict", "接受服务器的删除", [a.file], a.skipSnapshot === true) : null;
        resolveMock(a.file, a.choice);
        return { trashed: a.choice === "accept_delete" || a.choice === "use_theirs", snapshot_id: sid };
      })();
    case "svn_revert": {
      const gone = new Set<string>(a.files);
      const sid = takeSnapshot("revert", `还原 ${gone.size} 个文件`, a.files, a.skipSnapshot === true);
      state.status = state.status.filter((x) => !gone.has(x.path));
      return { snapshot_id: sid };
    }
    case "svn_add":
      state.status = state.status.map((x) => (a.files.includes(x.path) ? { ...x, status: "added", status_code: "added" } : x));
      return null;
    case "svn_cleanup":
      state.cleaned = true;
      return null;
    case "svn_delete_unversioned": {
      const gone = new Set<string>(a.files);
      const sid = takeSnapshot("delete_unversioned", `删除 ${gone.size} 个未跟踪文件`, a.files, a.skipSnapshot === true);
      state.status = state.status.filter((x) => !gone.has(x.path));
      return { snapshot_id: sid };
    }
    case "update_preflight":
      return (async () => {
        if (baseName === "upf-checking") return never();
        await sleep(120);
        if (baseName === "upf-check-failed") throw err("other", "svn: E170013: Unable to connect to a repository at URL 'https://svn.yunhe-tech.cn/repos/settle-center/trunk'\nsvn: E670008: nodename nor servname provided, or not known");
        return upf.preflightOf(baseName);
      })();
    case "update_preflight_diff":
      return (async () => {
        await sleep(80);
        return upf.preflightDiff(a.target, a.side);
      })();
    case "kept_local_list":
      return [...new Set([...upf.keptList(baseName), ...state.kept])];
    case "svn_update_with_choices":
      return (async () => {
        if (baseName === "upf-running") {
          await emit("svn-progress", { op: "update", line: "U    src/modules/settlement/export/SettlementExporter.java", files_done: 1 });
          await emit("svn-progress", { op: "update", line: "U    assets/brand/settle-logo.png", files_done: 2 });
          return never();
        }
        for (let i = 1; i <= 3; i++) {
          await emit("svn-progress", { op: "update", line: `U    src/modules/settlement/file${i}.java`, files_done: i });
          await sleep(120);
        }
        const res = upf.applyChoices(state, a.choices ?? {}, baseName);
        state.kept = res.kept_local;
        const files = Object.keys(a.choices ?? {}).length ? upf.preflightOf(baseName).files.map((f) => f.path) : [];
        const snap = a.skipSnapshot ? null : snapData.newSnapshot("update", `更新到 r${res.revision}`, files.map((p) => ({ path: p, status: "modified" })), { base_rev: upf.BASE, undoable: true, update: { from_rev: upf.BASE, to_rev: res.revision, targets: ["."], local_changed: files.length, conflicts: res.still_conflicted } });
        if (snap) state.snapshots = [snap, ...state.snapshots];
        return { ...res, snapshot_id: snap?.id ?? null, pinned_revision: null };
      })();
    case "svn_update":
    case "svn_commit":
    case "svn_log":
    case "svn_incoming_log":
    case "svn_blame":
    case "svn_revision_files":
    case "svn_incoming_count": {
      const cred = a.credentials as { password?: string } | null;
      if ((scenarioName === "login" || scenarioName === "login-saved") && !state.authOk) {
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
            if (baseName === "ws-update-failed" || baseName === "ws-update-detail") {
              throw err("other", "svn: E170013: Unable to connect to a repository at URL 'https://svn.internal.example.com:8443/repos/settlement/trunk'\nsvn: E670008: nodename nor servname provided, or not known");
            }
            const rev = a.revision ?? null;
            state.pinned = rev !== null && rev < 4824 ? rev : null;
            state.revision = rev ?? (upf.isUpf(baseName) ? upf.HEAD : 4824);
            state.incoming = rev !== null && rev < 4824 ? 4824 - rev : 0;
            return { snapshot_id: a.skipSnapshot ? null : "s1405", pinned_revision: state.pinned, revision: state.revision, changed: 3, conflicts: baseName === "ws-updated-conflict" || baseName === "tm-update-conflict" ? [fx.F_CONFLICT] : baseName.startsWith("conflict-entry") ? cfd.CF_ALL : [] };
          })();
        case "svn_commit": {
          if (baseName === "commit-submitting" || baseName === "commit-submitting-small") {
            // Same events the real backend sends: listing, then uploading content (stops at 2 / 4).
            void (async () => {
              const files = a.files as string[];
              // Also the exact-transfer events (`svn-transfer`): a plan, then progress with the file on the wire.
              const sizes = files.map((_, i) => 4_000 + ((i * 7919) % 90_000));
              const bytesTotal = sizes.reduce((x, y) => x + y, 0);
              await emit("svn-transfer", {
                op: "commit", kind: "plan", bytes_total: bytesTotal,
                files: files.map((path, i) => ({ path, action: "modify", size: sizes[i], dir: false })),
              });
              for (let i = 0; i < files.length; i++) {
                await emit("svn-progress", { op: "commit", line: files[i], files_done: i + 1, phase: "prepare", files_total: files.length });
                await emit("svn-transfer", { op: "commit", kind: "progress", phase: "prepare", index: i, path: files[i], files_done: i + 1, files_total: files.length, bytes_done: 0, bytes_total: bytesTotal });
              }
              for (let i = 1; i <= 2; i++) {
                await emit("svn-progress", { op: "commit", line: "", files_done: i, phase: "transmit", files_total: files.length });
                await emit("svn-transfer", {
                  op: "commit", kind: "progress", phase: "transmit", index: i < files.length ? i : null, path: files[i] ?? "",
                  files_done: i, files_total: files.length, bytes_done: sizes.slice(0, i).reduce((x, y) => x + y, 0), bytes_total: bytesTotal,
                });
              }
            })();
            return never();
          }
          if (baseName === "rv-rej") throw err("hook_rejected", "svn: E165001: Commit blocked by pre-commit hook (exit code 1) with output:\n撤销提交需要变更单号：请在提交说明里写上 CHG-xxxx", { hook_output: "撤销提交需要变更单号：请在提交说明里写上 CHG-xxxx" });
          if (baseName === "ci-rej-start") throw err("hook_rejected", "svn: E165001: Commit blocked by start-commit hook (exit code 1) with output:\n[start-commit] 拒绝：发版冻结中", { hook_name: "start-commit", hook_output: "[start-commit] 拒绝：发版冻结中" });
          if (baseName === "ci-rej-fault") {
            const script = "/Users/linzhiyuan/SvnRepos/team-docs/hooks/start-commit";
            const output = `${script}: line 77: commit-allower.pl: command not found`;
            throw err("hook_rejected", `svn: E165001: Commit blocked by start-commit hook (exit code 1) with output:\n${output}`, { hook_name: "start-commit", hook_output: output, hook_fault: { path: script, script: "start-commit", program: "commit-allower.pl", missing: true } });
          }
          if (baseName === "ci-rej-authz" || baseName === "ci-rej-hook") {
            if (baseName === "ci-rej-authz") throw err("authz_denied", `svn: E220004: Access denied: 'linzhiyuan' has no write access to '/commerce/settlement/trunk'\nsvn: E170013: Commit failed (details follow):\nsvn: E175013: Access to '/commerce/settlement/!svn/txr/4827-1/trunk' forbidden`);
            throw err("hook_rejected", `svn: E165001: Commit blocked by pre-commit hook (exit code 1) with output:\n[pre-commit] 拒绝：trunk 上禁止修改 svn:mergeinfo。\n如需合并，请联系仓库管理员 zhaoming@yunhe-tech.cn`, { hook_name: "pre-commit", hook_output: "[pre-commit] 拒绝：trunk 上禁止修改 svn:mergeinfo。\n如需合并，请联系仓库管理员 zhaoming@yunhe-tech.cn" });
          }
          if (baseName === "commit-out-of-date") {
            throw err("out_of_date", `svn: E155011: File out of date: '/trunk/${fx.F_RATE}'`, { code: "E155011" });
          }
          // The server's post-commit: a success message, or a hook that failed after the commit.
          const post =
            baseName === "commit-server-message"
              ? { server_message: "提交成功，版本 4822。\n构建流水线已经开始，结果会发到结算组的群里。" }
              : baseName === "commit-post-warning"
                ? { post_commit_warning: "Warning: post-commit hook failed (exit code 1) with output:\nmail server down" }
                : {};
          const gone = new Set<string>(a.files);
          const group: string | null = a.changelist ?? null;
          const done = group ? state.status.filter((x) => gone.has(x.path) && x.changelist === group) : state.status.filter((x) => gone.has(x.path));
          state.status = state.status.filter((x) => !done.includes(x));
          state.revision += 1;
          return group
            ? { revision: state.revision, changelist_remaining: state.status.filter((x) => x.changelist === group).length }
            : { revision: state.revision, ...post };
        }
        case "svn_log":
          if (isConflictBoard(baseName) && a.target && a.limit === 1) return cfd.serverEntry(a.target);
          if (baseName === "history-loading-more" && a.before) return never();
          return filterLog(a);
        case "svn_incoming_log":
          return [...notifyDemo.commitsOf(String(a.path)), ...(state.incoming ? (upf.isUpf(baseName) ? upf.incomingLog : fx.incomingLog) : [])];
        case "svn_blame":
          return fx.blame;
        case "svn_revision_files":
          return revFiles(Number(a.revision));
        default: {
          const n = a.path === fx.workspaces[0].path ? state.incoming : (fx.incomingByPath[a.path] ?? 0);
          const files = n === 0 ? 0 : a.path === fx.workspaces[0].path ? fx.incomingFilesMain : (fx.incomingFilesByPath[a.path] ?? n);
          if (upf.isUpf(baseName) && a.path === fx.workspaces[0].path) return { base: state.revision, head: state.revision + n, count: n, files: n ? 9 : 0, both_changed: n ? 7 : 0 };
          return { base: state.revision, head: state.revision + n, count: n, files };
        }
      }
    }
    case "svn_precommit_check":
      return (async () => {
        if (baseName === "precommit-checking") return never();
        state.cancelRequested = false;
        for (let i = 0; i < 6; i++) {
          await sleep(50);
          if (state.cancelRequested) throw err("cancelled", "已取消");
        }
        if (baseName === "precommit-failed") {
          throw err("other", "svn: E000013: Can't open file '/Users/lin/work/settlement/.svn/pristine/7a/7a9f2c4e1b8d.svn-base': Permission denied\nsvn: E200009: Could not obtain diff for all selected targets.");
        }
        if (!isPrecommit(baseName)) return { findings: [] };
        const files = new Set<string>(a.files);
        return { findings: precommitFindings(baseName).filter((f) => (f.kind === "unadded" ? !files.has(f.file) : files.has(f.file))) };
      })();
    case "svn_message_history":
      return fx.messageHistory;
    case "svn_checkout":
      if (scenarioName === "set2-checkout-failed") {
        return sleep(300).then(() => {
          throw err("other", "svn: E170013: Unable to connect to a repository at URL 'svn://repo.internal/commerce/order-gateway/trunk'\nsvn: E731001: No such host is known.");
        });
      }
      return fakeCheckout(a.dest, a.url);
    case "svn_cancel":
      state.cancelRequested = true;
      return null;
    case "repo_layout":
      return brd.layoutFor((state.workspaces.find((x) => x.path === a.path) ?? fx.workspaces[0]).url ?? "");
    case "repo_branches":
      if (baseName === "br-loading") return never();
      if (baseName === "br-failed") return sleep(200).then(() => { throw err("other", "svn: E170013: Unable to connect to a repository at URL 'svn://repo.internal/commerce/settlement'\nsvn: E731001: No such host is known."); });
      return sleep(180).then(() => brd.branchList(baseName === "br-nodir" || baseName === "nb-nodir"));
    case "repo_list":
      return sleep(150).then(() => brd.listOf(String(a.url)));
    case "branch_create": {
      const name = String(a.name ?? String(a.toUrl).split("/").pop() ?? "");
      if (/[\s\\:*?"<>|]/.test(name) || !name) throw err("invalid_name", "名称无效：不能为空，也不能包含空格和 \\ : * ? \" < > |");
      if (brd.branchItems.some((b) => b.url === a.toUrl)) throw err("duplicate_name", `已经有叫 ${name} 的分支或标签`);
      if (baseName === "nb-creating") return never();
      return sleep(600).then(() => {
        const kind = a.kind === "tag" ? "tag" : "branch";
        brd.branchItems.push({ kind, name, url: String(a.toUrl), rev: 4827, author: "林致远", date: new Date().toISOString() });
        return { revision: 4827, url: String(a.toUrl) };
      });
    }
    case "svn_switch":
      return (async () => {
        const w = state.workspaces.find((x) => x.path === a.path) ?? fx.workspaces[0];
        if (baseName === "sw-running") {
          await emit("svn-progress", { op: "switch", line: "U    src/main/java/com/yunhe/coupon/CouponService.java", files_done: 1 });
          await emit("svn-progress", { op: "switch", line: "A    src/main/java/com/yunhe/coupon/StackRule.java", files_done: 2 });
          return never();
        }
        for (let i = 1; i <= 3; i++) {
          await emit("svn-progress", { op: "switch", line: `U    src/main/java/com/yunhe/file${i}.java`, files_done: i });
          await sleep(120);
        }
        if (baseName === "sw-failed") throw err("other", "svn: E170013: Unable to connect to a repository at URL 'svn://repo.internal/commerce/settlement/branches/coupon-stacking'\nsvn: E670008: nodename nor servname provided, or not known");
        const snap = snapData.newSnapshot("switch", "切换分支", state.status.filter((x) => x.status_code !== "unversioned").slice(0, 3).map((x) => ({ path: x.path })), {
          undoable: true,
          switch: { from_url: w.url ?? "", from_rev: w.revision ?? state.revision, to_url: String(a.url), to_rev: 4826, local_changed: 3, incomplete: false },
        });
        state.snapshots = [snap, ...state.snapshots];
        w.url = String(a.url);
        w.branch = brd.branchField(w.url);
        return { revision: 4826, changed: 4, conflicts: baseName === "sw-conflict" ? [fx.F_CONFLICT] : [], snapshot_id: snap.id };
      })();
    case "switch_undo":
      return sleep(400).then(() => {
        const sn = state.snapshots.find((x) => x.id === a.snapshotId);
        const w = state.workspaces.find((x) => x.path === a.path) ?? fx.workspaces[0];
        if (sn?.switch) {
          w.url = sn.switch.from_url;
          w.branch = brd.branchField(w.url);
          sn.undone = true;
          sn.undoable = false;
        }
        return { revision: state.revision, files: [], restored: 3, kept: 0, failed: 0, cancelled: false, conflicts: [], new_snapshot_id: null };
      });
    case "repo_rev_exists":
      return sleep(200).then(() => Number(a.revision) > 0 && Number(a.revision) <= brd.HEAD_REV);
    case "merge_eligible":
      return sleep(250).then(() => (String(a.sourceUrl ?? "").endsWith("/trunk") ? brd.syncRevs : brd.eligibleRevs));
    case "merge_precheck": {
      if (baseName === "mg-blocked") return { local_changes: 5, conflicts: 0, mixed_revisions: false, min_rev: state.revision, max_rev: state.revision };
      if (baseName === "mg-blocked-conflict") return { local_changes: 6, conflicts: 1, mixed_revisions: false, min_rev: state.revision, max_rev: state.revision };
      if (baseName === "mg-blocked-mixed") return { local_changes: 0, conflicts: 0, mixed_revisions: true, min_rev: 4790, max_rev: state.revision };
      const conflicts = state.status.filter((x) => (x.conflict_kinds?.length ?? 0) > 0).length;
      const changed = state.status.filter((x) => x.status_code !== "unversioned").length;
      return { local_changes: changed, conflicts, mixed_revisions: false, min_rev: state.revision, max_rev: state.revision };
    }
    case "merge_preview":
      return sleep(300).then(() => brd.previewOf(a.revs ?? []));
    case "svn_merge":
      return (async () => {
        if (baseName === "mg-running") {
          await emit("svn-progress", { op: "merge", line: "--- Merging r3291 into '.':", files_done: 0 });
          await emit("svn-progress", { op: "merge", line: "A    src/main/java/com/yunhe/coupon/StackRule.java", files_done: 1 });
          return never();
        }
        await sleep(700);
        const revs = (a.revs as number[] | undefined)?.length ? (a.revs as number[]) : brd.eligibleRevs.map((r) => r.revision);
        const picked = brd.eligibleRevs.filter((r) => revs.includes(r.revision));
        const conflict = baseName === "mg-conflict";
        const plain = (path: string, status: string): SvnStatus => ({ path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] });
        const added: SvnStatus[] = [
          plain("src/main/java/com/yunhe/coupon/StackRule.java", "added"),
          plain("src/main/java/com/yunhe/coupon/CouponService.java", "modified"),
          { ...plain(".", "normal"), prop_status: "modified" },
          ...(conflict ? [{ ...plain("src/views/TemplateList.vue", "conflicted"), conflict_kinds: ["text"] } as SvnStatus] : []),
        ];
        state.status = [...state.status.filter((x) => !added.some((y) => y.path === x.path)), ...added];
        const snap = snapData.newSnapshot("merge", "合并 branches/coupon-stacking", [], {
          undoable: true,
          merge: { source_url: String(a.sourceUrl ?? `${brd.ROOT_URL}/branches/coupon-stacking`), revs: revs, base_url: `${brd.ROOT_URL}/trunk`, base_rev: state.revision, status_before: [], incomplete: false },
        });
        state.snapshots = [snap, ...state.snapshots];
        return {
          changed: 7,
          conflicts: conflict ? ["src/views/TemplateList.vue"] : [],
          mergeinfo_changed: true,
          snapshot_id: snap.id,
          suggested_message: `合并 branches/coupon-stacking 的 ${picked.map((r) => `r${r.revision}`).join("、")}\n\n${picked.map((r) => `r${r.revision} ${r.message}`).join("\n")}`,
        };
      })();
    case "merge_undo":
      return sleep(300).then(() => {
        const gone = new Set(["src/main/java/com/yunhe/coupon/StackRule.java", "src/main/java/com/yunhe/coupon/CouponService.java", ".", "src/views/TemplateList.vue"]);
        state.status = state.status.filter((x) => !gone.has(x.path));
        return { reverted: 7, removed: [], failed: [], new_snapshot_id: null, clean: true };
      });
    case "svn_revert_commits_precheck": {
      const revs = [...(a.revisions as number[])].sort((x, y) => y - x);
      const conflicts = state.status.filter((x) => (x.conflict_kinds?.length ?? 0) > 0).length;
      const changed = state.status.filter((x) => x.status_code !== "unversioned").length;
      const notUpdated = revs.filter((r) => r > state.revision);
      const blockedKind = notUpdated.length ? "not_in_working_copy" : changed > 0 ? "not_clean" : null;
      return {
        local_changes: changed,
        conflicts,
        mixed_revisions: false,
        min_rev: state.revision,
        max_rev: state.revision,
        wc_revision: state.revision,
        not_updated: notUpdated,
        branch_creation: [],
        revisions: revs.map((r) => ({ revision: r, author: "高远", date: "2026-12-16T09:12:00.000000Z", message: `第 ${r} 次提交`, summary: `第 ${r} 次提交`, files: 2, branch_creation: false })),
        can_revert: blockedKind === null,
        blocked_kind: blockedKind,
        blocked_reason: blockedKind === "not_in_working_copy" ? `${notUpdated.map((r) => `r${r}`).join("、")} 还没更新到本地，先更新再撤销` : blockedKind === "not_clean" ? `工作副本有 ${changed} 个本地改动，提交或贮藏后才能撤销` : null,
      };
    }
    case "svn_revert_commits_preview":
      return sleep(300).then(() => ({
        files: [
          ...(baseName === "rv-dry-conf" ? [{ path: "src/api/home.ts", status: "C", prop_status: "", conflict: true, prop: false, mergeinfo: false }] : []),
          { path: "src/views/TemplateList.vue", status: "U", prop_status: "", conflict: false, prop: false, mergeinfo: false },
          { path: ".", status: "", prop_status: "U", conflict: false, prop: true, mergeinfo: true },
        ],
        skipped: [],
      }));
    case "svn_revert_commits":
      if (baseName === "rv-work") return emit("svn-progress", { op: "revert_commits", line: "U    src/views/TemplateList.vue", files_done: 1 }).then(() => never());
      return sleep(500).then(() => {
        if (baseName === "rv-conflict") state.status = [{ path: "src/api/home.ts", status: "conflicted", status_code: "conflicted", prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: ["src/api/home.ts.mine", "src/api/home.ts.r4821", "src/api/home.ts.r4820"], conflict_kind: "text", conflict_kinds: ["text"] } as SvnStatus];
        else state.status = [{ path: "src/views/TemplateList.vue", status: "modified", status_code: "modified", prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] }];
        const revs = [...(a.revisions as number[])].sort((x, y) => y - x);
        return {
          changed: 1,
          conflicts: baseName === "rv-conflict" ? ["src/api/home.ts"] : [],
          files: [{ path: "src/views/TemplateList.vue", status: "U", prop_status: "", conflict: false, prop: false, mergeinfo: false }],
          mergeinfo_changed: true,
          snapshot_id: "s1500",
          suggested_message: revs.length === 1 ? `撤销 r${revs[0]}：第 ${revs[0]} 次提交` : `撤销 ${revs.map((r) => `r${r}`).join("、")}\n\n${revs.map((r) => `r${r} 第 ${r} 次提交`).join("\n")}`,
        };
      });
    case "svn_restore_options": {
      const kind = baseName === "rs-renamed" ? "renamed" : baseName === "rs-deleted" ? "deleted" : "normal";
      return {
        kind,
        node_kind: baseName === "rs-dir" ? "dir" : "file",
        target: String(a.target),
        current_path: kind === "renamed" ? "src/views/TemplateIndex.vue" : null,
        changed_rev: kind === "normal" ? null : 4819,
        changed_author: kind === "normal" ? null : "沈佳宁",
        changed_message: kind === "renamed" ? "模板列表改名为 TemplateIndex，统一命名" : kind === "deleted" ? "删除不再使用的模板列表页" : null,
        exists_now: kind === "normal",
        has_local_changes: baseName === "rs-dlg-local",
        base_revision: state.revision,
      };
    }
    case "svn_restore_to_revision":
      return sleep(400).then(() => ({ node_kind: "file", action: "overwrite", path: String(a.target), command: `svn export --force ${brd.ROOT_URL}/trunk/${a.target}@${a.revision} ${a.target}`, changed: 0, files: [], conflicts: [], snapshot_id: "s1501" }));
    case "svn_restore_undo":
      return sleep(300).then(() => ({ reverted: [], removed: [], failed: [], files: [], new_snapshot_id: null }));
    case "svn_compare":
      return sleep(300).then(() => ({
        rev_a: Number(a.revA),
        rev_b: a.revB === "WORKING" ? null : Number(a.revB),
        target: a.target ?? ".",
        files: baseName === "cmp-empty" ? [] : [
          { path: "src/views/TemplateList.vue", kind: "file", item: "modified", props: "none", local_change: false, conflicted: false },
          { path: "src/api/home.ts", kind: "file", item: "added", props: "none", local_change: false, conflicted: false },
          { path: "src/views/legacy/OldTemplateEditorWithAVeryLongName.vue", kind: "file", item: "deleted", props: "none", local_change: false, conflicted: false },
        ],
      }));
    case "svn_compare_file":
      return sleep(200).then(() => ({ path: String(a.target), binary: false, too_large: null, added: 1, removed: 1, hunks: [{ old_start: 1, old_len: 1, new_start: 1, new_len: 1, header: "", lines: [{ kind: "del", old_no: 1, new_no: null, text: "旧内容" }, { kind: "add", old_no: null, new_no: 1, text: "新内容" }] }], props: [] }));
    case "svn_relocate_check":
      if (baseName === "rl-unreach") return sleep(300).then(() => { throw err("other", "svn: E170013: Unable to connect to a repository at URL 'svn://repo.invalid/commerce'\nsvn: E670008: nodename nor servname provided, or not known"); });
      if (baseName === "rl-mismatch") return sleep(300).then(() => { throw err("uuid_mismatch", "新地址上的仓库和这个工作副本不是同一个"); });
      return sleep(300).then(() => ({
        old_root: "svn://repo.internal/commerce",
        new_root: "svn://repo.example.com/commerce",
        old_uuid: "5c1f0a52-7a1e-4e0b-9b52-2d7a1c0e9f01",
        new_uuid: "5c1f0a52-7a1e-4e0b-9b52-2d7a1c0e9f01",
        same_repository: true,
        new_wc_url: String(a.newUrl),
        path_matches: true,
        others: [
          { path: fx.workspaces[1].path, name: fx.workspaces[1].name, url: fx.workspaces[1].url, uuid: "5c1f0a52-7a1e-4e0b-9b52-2d7a1c0e9f01", uuid_match: true },
          { path: fx.workspaces[2].path, name: fx.workspaces[2].name, url: fx.workspaces[2].url, uuid: "5c1f0a52-7a1e-4e0b-9b52-2d7a1c0e9f01", uuid_match: true },
          { path: fx.workspaces[3].path, name: fx.workspaces[3].name, url: "svn://other.example.com/shared/common-lib/tags/v2.4.0", uuid: "9a0b1c2d-0000-4000-8000-000000000001", uuid_match: false },
        ],
        can_relocate: true,
        reason: null,
      }));
    case "svn_relocate":
      if (baseName === "rl-err") return sleep(400).then(() => { throw err("other", "svn: E170013: Unable to connect to a repository at URL 'svn://repo.example.com/commerce'"); });
      return sleep(400).then(() => ({ url: String(a.newUrl), outcomes: [{ path: String(a.path), ok: true, error: null }, ...(a.others as string[]).map((p) => ({ path: p, ok: true, error: null }))] }));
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
const COMMIT_SCENARIOS = ["commit", "commit-submitting", "commit-submitting-small", "commit-success", "commit-out-of-date", "commit-history", "commit-server-message", "commit-post-warning"];
const isCommitScenario = (name: string) => COMMIT_SCENARIOS.includes(name) || isPrecommit(name) || name.startsWith("ci-");

export function installMock() {
  // The time machine's "今天 / 昨天" follow the design's timeline (12-16 afternoon), not the machine clock.
  setTmClock(() => new Date("2026-12-16T15:30:00").getTime());
  // ?still=1 (screenshots): skip transitions so a dialog or toast is fully drawn when captured.
  if (params.get("still") === "1") {
    const css = document.createElement("style");
    // Headless virtual time never fires requestAnimationFrame, so enter transitions would stay at their first frame.
    css.textContent = "*, *::before, *::after { transition: none !important; } .cf-wrap, .cf-reveal, .cf-reveal.anim { animation: none !important; } [class*='-enter-from'] { opacity: 1 !important; transform: none !important; } .pk-card-leave-active { display: none !important; }";
    document.head.appendChild(css);
  }
  localStorage.setItem("opensvn.theme", state.theme);
  // 服务端场景：除了「第一次设置」，本机节点都已经设置过
  if (baseName === "srv-local-setup") localStorage.removeItem("opensvn.server.setup");
  else if (scenarioName.startsWith("srv-")) localStorage.setItem("opensvn.server.setup", "1");
  const draftKey = `opensvn.draft.${fx.workspaces[0].path}`;
  if (isCommitScenario(baseName) && baseName !== "commit-history") localStorage.setItem(draftKey, COMMIT_MESSAGE);
  else localStorage.removeItem(draftKey);
  if (scenarioName === "welcome" || scenarioName === "welcome-small" || scenarioName.startsWith("setup-") || scenarioName.startsWith("set2-welcome") || scenarioName.startsWith("set2-setup") || scenarioName.startsWith("set2-checkout")) {
    localStorage.removeItem("opensvn.currentWc");
  } else {
    localStorage.setItem("opensvn.currentWc", fx.workspaces[0].path);
  }
  // Fake preload bridge, only when the real one (Electron) is absent.
  if (!window.opensvn) {
    window.opensvn = {
      invoke: async (cmd, payload) => {
        // What was asked of remote nodes, for the UI tests.
        const node = String((payload as { node?: unknown } | undefined)?.node ?? "");
        if (node.startsWith("ssh-")) (window.__sshCalls ??= []).push(`${node} ${cmd}`);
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
      appVersion: async () => APP_VERSION,
      revealInFolder: async () => {},
      appPath: async (n: string) => (n === "desktop" ? "/Users/linzhiyuan/Desktop" : n === "open" ? "/tmp/opensvn-open" : "/Users/linzhiyuan"),
      // Nothing is opened in the demo; the paths are kept so the UI tests can read them.
      openPath: async (target: string) => {
        (window.__opened ??= []).push(target);
        return "";
      },
      openDialog: async (o: { filters?: { extensions: string[] }[] }) => (o?.filters?.some((f) => f.extensions.includes("patch")) ? "/Users/linzhiyuan/Downloads/fee-tier-hotfix.patch" : o?.filters?.some((f) => f.extensions.includes("dump")) ? (window.__dumpPick ?? "/Users/linzhiyuan/Downloads/payment-core.dump") : "/Users/linzhiyuan/Workspace"),
      savePath: async (o: { defaultPath?: string }) => o.defaultPath ?? null,
      saveTextFile: async (o: { defaultName?: string }) => `/Users/linzhiyuan/Downloads/${o.defaultName ?? "file.txt"}`,
      lang: createLangMock(params),
      notify: notifyDemo.bridge,
      update: createUpdateMock(APP_VERSION, auInit(params.get("update") ?? (baseName.startsWith("au-") ? baseName.slice(3) : null)), params.get("prompt") === "1"),
    };
  }
}

/** Click the first button (inside `within`) whose text contains `text`. */
async function clickText(text: string, within = "body") {
  const find = () => Array.from(document.querySelectorAll<HTMLElement>(`${within} button`)).find((b) => b.textContent?.includes(text));
  await waitFor(find);
  find()?.click();
}

async function waitFor(cond: () => unknown, ms = 4000) {
  for (let i = 0; i < ms / 20 && !cond(); i++) await sleep(20);
}

/** Scenarios of the workspace, commit and history pages. */
/** Branch, switch, merge scenarios (br-*, sw-*, nb-*, mg-*, hp-*, ci-merge, ci-rej-*). Returns true when it handled the name. */
async function runBranchScenario(router: Router): Promise<boolean> {
  const n = baseName;
  if (!/^(br|sw|nb|mg|hp)-/.test(n) && n !== "ci-merge" && !n.startsWith("ci-rej-")) return false;
  const path = fx.workspaces[0].path;
  const wc = useWcStore();
  const br = useBranchStore();
  const mg = useMergeStore();
  const tm = useTmStore();
  const hs = useHistoryStore();
  await waitFor(() => wc.snap(path) || wc.errors[path]);
  await waitFor(() => document.querySelector("[data-br-chip]"));
  const chip = () => document.querySelector("[data-br-chip]");
  const item = (name: string) => brd.branchItems.find((b) => b.name === name)!;
  const ready = () => waitFor(() => br.phase === "ready");
  const openMenu = async () => {
    br.openMenu(chip());
    await ready();
  };
  const startMerge = async (opts: { conflict?: boolean } = {}) => {
    await mg.openPanel({ srcUrl: item("coupon-stacking").url });
    await waitFor(() => mg.panel.elPhase === "ready" && mg.panel.prePhase === "ready");
    void opts;
  };
  const merged = async () => {
    await startMerge();
    mg.setMode("all");
    await mg.runMerge();
    await waitFor(() => mg.recordOf(path));
  };
  switch (n) {
    case "br-menu":
    case "br-menu-small":
      await openMenu();
      break;
    case "br-loading":
    case "br-failed":
      br.openMenu(chip());
      await sleep(n === "br-failed" ? 500 : 60);
      break;
    case "br-search":
      await openMenu();
      br.menu.q = "coupon";
      break;
    case "br-nomatch":
      await openMenu();
      br.menu.q = "hotfix";
      break;
    case "br-alltags":
      await openMenu();
      br.menu.allTags = true;
      break;
    case "br-nodir":
      await openMenu();
      break;
    case "sw-confirm-changes":
    case "sw-confirm-clean":
    case "sw-confirm-rev":
    case "sw-confirm-tag":
    case "sw-confirm-blocked":
      if (n !== "sw-confirm-blocked") state.status = state.status.filter((x) => x.status_code !== "conflicted");
      await wc.refresh(path);
      await openMenu();
      br.pick(item(n === "sw-confirm-tag" ? "v3.8.2" : "coupon-stacking"));
      if (n === "sw-confirm-rev") {
        br.menu.revMode = "rev";
        br.menu.rev = "3300";
      }
      break;
    case "sw-running":
    case "sw-done":
    case "sw-conflict":
    case "sw-failed":
    case "sw-undo-confirm":
    case "sw-undo-later":
      state.status = state.status.filter((x) => x.status_code !== "conflicted");
      await wc.refresh(path);
      await openMenu();
      br.pick(item("coupon-stacking"));
      await sleep(40);
      void br.confirmSwitch();
      if (n === "sw-undo-confirm" || n === "sw-undo-later") {
        await waitFor(() => state.snapshots.some((x) => x.kind === "switch"));
        if (n === "sw-undo-later") {
          // 切换之后又改过其中两个文件：撤销时要逐个选保留还是覆盖。
          const sn = state.snapshots.find((x) => x.kind === "switch")!;
          sn.files.slice(0, 2).forEach((f, i) => Object.assign(f, { changed_later: true, changed_at: Date.now() - 600_000, current_stats: { added: 2 + i, removed: 1 } }));
          sn.changed_later_count = 2;
        }
        await sleep(300);
        await tm.reload({ quiet: true });
        await tm.openDrawer({ snapId: tm.list.find((x) => x.kind === "switch")?.id, step: "undo" });
      }
      break;
    case "nb-dialog":
    case "nb-dup":
    case "nb-badchar":
    case "nb-src-menu":
    case "nb-browse":
    case "nb-nodir":
    case "nb-creating":
    case "nb-done":
    case "nb-tag":
      br.openNew(n === "nb-tag" ? "tag" : "branch");
      await ready().catch(() => undefined);
      await sleep(200);
      if (n === "nb-dup") br.nb.name = "coupon-stacking";
      if (n === "nb-badchar") br.nb.name = "channel fee tier";
      if (n === "nb-src-menu") br.nb.srcMenu = true;
      if (n === "nb-browse") {
        br.nb.browse = "src";
      }
      if (n === "nb-creating" || n === "nb-done") {
        br.nb.name = "feature-channel-fee-tier";
        await sleep(40);
        void br.createNew();
      }
      break;
    case "mg-loading":
    case "mg-preview-loading":
      void mg.openPanel({ srcUrl: item("coupon-stacking").url });
      if (n === "mg-preview-loading") {
        await waitFor(() => mg.panel.elPhase === "ready" && mg.panel.prePhase === "ready");
        mg.setMode("all");
        void mg.openPreview();
      }
      break;
    case "mg-panel":
    case "mg-blocked":
    case "mg-blocked-conflict":
    case "mg-blocked-mixed":
      await startMerge();
      break;
    case "mg-sync": {
      // 在分支工作副本里「合并」：来源默认 trunk，把 trunk 的新改动同步过来。
      const w = state.workspaces.find((x) => x.path === path)!;
      w.url = item("coupon-stacking").url;
      w.branch = brd.branchField(w.url);
      await useWorkspaceStore().load();
      await br.loadLayout();
      await mg.openPanel();
      await waitFor(() => mg.panel.elPhase === "ready" && mg.panel.prePhase === "ready");
      break;
    }
    case "mg-pick":
      await startMerge();
      mg.togglePick(3296);
      mg.togglePick(3299);
      break;
    case "mg-preview":
      await startMerge();
      mg.setMode("all");
      await mg.openPreview();
      await waitFor(() => mg.panel.pvPhase === "ready");
      break;
    case "mg-running":
      await startMerge();
      mg.setMode("all");
      void mg.runMerge();
      break;
    case "mg-done":
    case "mg-conflict":
      await merged();
      break;
    case "mg-undo-confirm": {
      await merged();
      mg.askUndo(mg.recordOf(path)?.snapshotId);
      break;
    }
    case "hp-branch":
    case "hp-pick":
      await router.replace("/history");
      await waitFor(() => document.querySelector(".h2-lg"));
      br.histView = item("coupon-stacking");
      await sleep(900);
      if (n === "hp-pick") {
        document.querySelectorAll<HTMLElement>(".h2-lg .cb:not(.dis)").forEach((c, i) => i < 2 && c.click());
      }
      void hs;
      break;
    case "ci-merge":
      await merged();
      await router.replace("/commit");
      break;
    case "ci-rej-authz":
    case "ci-rej-hook":
    case "ci-rej-start":
    case "ci-rej-fault":
      await merged();
      await router.replace("/commit");
      await waitFor(() => document.querySelector(".cm-submit:not(.dis)"));
      (document.querySelector(".cm-submit") as HTMLElement | null)?.click();
      break;
    default:
      return false;
  }
  return true;
}

async function runPageScenario(router: Router) {
  if (await runBranchScenario(router)) return;
  if (await runAcScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runDpScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runExScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runUpfScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runXfScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runAhScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runAuScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  if (await runRbScenario(router, { waitFor, sleep, path: fx.workspaces[0].path, name: baseName })) return;
  const path = fx.workspaces[0].path;
  const wc = useWcStore();
  const view = useWsViewStore();
  const cs = useCommitStore();
  const hs = useHistoryStore();
  const cf = useConflictStore();
  const tm = useTmStore();
  const loaded = () => waitFor(() => wc.snap(path) || wc.errors[path]);
  /** Open the conflict page on a file and wait for its detail. */
  const openConflict = async (file: string) => {
    await loaded();
    await router.replace({ name: "conflict", query: { file } });
    await waitFor(() => cf.get(path, file)?.phase === "ready");
    await sleep(40);
  };
  const clickSubmit = async () => {
    await waitFor(() => document.querySelector(".cm-submit:not(.dis)"));
    (document.querySelector(".cm-submit") as HTMLElement | null)?.click();
  };
  const pod = usePodStore();
  const go = (to: string) => router.replace(to);
  const cl = useClStore();
  const st = useStashStore();
  const wsReady = async () => {
    await loaded();
    await waitFor(() => document.querySelector(".ws-list"));
    await sleep(60);
  };
  const toGroups = async () => {
    await wsReady();
    cl.view = "group";
    await sleep(80);
  };
  const click = async (sel: string) => {
    await waitFor(() => document.querySelector(sel));
    (document.querySelector(sel) as HTMLElement | null)?.click();
    await sleep(60);
  };
  const pickFiles = (files: string[]) => {
    view.selected = files;
    view.multiMode = files.length > 1;
    view.focus = files[0] ?? null;
  };
  if (baseName.endsWith("-loading") && baseName !== "ws-loading" && baseName !== "br-loading" && !baseName.startsWith("srv-")) {
    // The loading boards: open the page / drawer, the held command keeps the skeleton on screen.
    switch (baseName) {
      case "files-loading":
        await wsReady();
        useFilesStore().setTab(path, "all");
        return;
      case "diff-loading":
        await router.replace("/workspace");
        return;
      case "commit-loading":
        await router.replace("/commit");
        return;
      case "history-loading":
        hs.mode = "diff";
        await router.replace("/history");
        return;
      case "history-blame-loading":
        hs.mode = "blame";
        hs.selected = 4821;
        await router.replace("/history");
        return;
      case "conflict-loading":
        await router.replace({ name: "conflict" });
        return;
      case "conflict-detail-loading":
        await loaded();
        await router.replace({ name: "conflict", query: { file: cfd.CF_HANDLER } });
        return;
      case "tm-loading":
        await loaded();
        void tm.openDrawer({});
        return;
      case "tm-preview-loading":
        await loaded();
        void tm.openDrawer({ snapId: "s1430" });
        return;
      case "stash-loading":
        await wsReady();
        void st.openTab("stash");
        return;
      case "stash-preview-loading":
        await wsReady();
        void st.openTab("stash", "st1");
        return;
    }
  }
  if (baseName === "files") {
    await wsReady();
    useFilesStore().setTab(path, "all");
    await waitFor(() => document.querySelector(".fr:not(.ld)"));
    await sleep(120);
    return;
  }
  const SRC = "src/modules/settlement";
  if (cld.isClBoard(baseName)) {
    const stashOpen = async (id?: string, then?: () => Promise<void> | void) => {
      await toGroups();
      await st.openTab("stash", id);
      await sleep(200);
      await then?.();
    };
    switch (baseName) {
      case "cl-status":
        await wsReady();
        cl.view = "status";
        return;
      case "cl-fold":
        await toGroups();
        cl.toggleFold(cld.G_FEE, true);
        return;
      case "cl-search":
        await toGroups();
        view.search = "Refund";
        return;
      case "cl-multi":
        await toGroups();
        pickFiles([fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER]);
        return;
      case "cl-pick":
      case "cl-pick-multi":
      case "cl-pick-new":
      case "cl-pick-status":
        if (baseName === "cl-pick-status") await wsReady();
        else await toGroups();
        pickFiles(baseName === "cl-pick-multi" ? [fx.F_CLEARING, fx.F_UNTRACKED, "pom.xml"] : [fx.F_CLEARING]);
        await sleep(60);
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "L", shiftKey: true, metaKey: true, ctrlKey: true }));
        if (baseName === "cl-pick-new") {
          await waitFor(() => document.querySelector(".pk-pop input"));
          const input = document.querySelector<HTMLInputElement>(".pk-pop input");
          if (input) {
            input.value = "接口联调2";
            input.dispatchEvent(new Event("input"));
          }
        }
        return;
      case "cl-ctx":
      case "cl-ctx-u": {
        await toGroups();
        const f = baseName === "cl-ctx" ? fx.F_CLEARING : fx.F_UNTRACKED;
        await waitFor(() => document.querySelector(`.ws-row[data-path="${CSS.escape(f)}"]`));
        const row = document.querySelector<HTMLElement>(`.ws-row[data-path="${CSS.escape(f)}"]`);
        const r = row?.getBoundingClientRect();
        row?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: (r?.left ?? 0) + 120, clientY: (r?.top ?? 0) + 16 }));
        return;
      }
      case "cl-new":
      case "cl-new-dup":
        await toGroups();
        await click(".lh-top .btn");
        if (baseName === "cl-new-dup") {
          await waitFor(() => cl.edit);
          if (cl.edit) cl.edit.value = cld.G_FEE;
          await cl.commitEdit();
        }
        return;
      case "cl-new-drop":
        await toGroups();
        cl.startNew([fx.F_CLEARING, fx.F_RATE], 1);
        return;
      case "cl-new-empty":
        await toGroups();
        return;
      case "cl-gmenu":
        await loaded();
        await router.replace("/commit");
        cl.view = "group";
        await waitFor(() => document.querySelector(".cg-g"));
        await click('.cg-g .btn[title="分组操作"]');
        return;
      case "cl-rename":
        await toGroups();
        cl.startRename(cld.G_REFUND);
        return;
      case "cl-deleted":
        await loaded();
        await router.replace("/commit");
        cl.view = "group";
        await waitFor(() => document.querySelector(".cg-g"));
        await click('.cg-g .btn[title="分组操作"]');
        await waitFor(() => document.querySelectorAll(".ctx-menu .side-menu-item")[1]);
        (document.querySelectorAll(".ctx-menu .side-menu-item")[1] as HTMLElement | undefined)?.click();
        return;
      case "ci-scope-menu":
      case "ci-group":
      case "ci-group-blocked":
      case "ci-group-only-conf":
      case "ci-group-done":
      case "ci-group-left":
        await loaded();
        await router.replace("/commit");
        await waitFor(() => document.querySelector(".cm-scope"));
        if (baseName === "ci-scope-menu") await click(".cm-scope");
        else {
          cs.setScope(path, baseName === "ci-group-only-conf" ? cld.G_REFUND : baseName === "ci-group-blocked" ? cld.G_REFUND : cld.G_FEE);
          await sleep(120);
          if (baseName === "ci-group-done" || baseName === "ci-group-left") {
            if (baseName === "ci-group-left") {
              const first = document.querySelector<HTMLElement>(".cm-tr.file .cb");
              first?.click();
              await sleep(40);
            }
            await clickSubmit();
          }
        }
        return;
      case "st-dialog":
      case "st-dialog-unt":
      case "st-dialog-sel":
      case "st-dialog-group":
      case "st-dialog-group-cf":
      case "st-dialog-fail":
        await toGroups();
        if (baseName === "st-dialog-sel") {
          pickFiles([fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER]);
          st.openDialog({ scope: "sel", ids: [fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER] });
        } else if (baseName === "st-dialog-group" || baseName === "st-dialog-group-cf") st.openDialog({ scope: "group", gid: baseName === "st-dialog-group" ? cld.G_FEE : cld.G_REFUND });
        else st.openDialog({ untracked: baseName === "st-dialog-unt" });
        if (baseName === "st-dialog-fail") {
          await sleep(120);
          await st.save();
        }
        return;
      case "st-done":
      case "st-done-status":
        if (baseName === "st-done-status") await wsReady();
        else await toGroups();
        st.openDialog({ scope: "group", gid: cld.G_FEE });
        await st.save();
        return;
      case "st-list":
      case "st-empty":
        await stashOpen();
        return;
      case "st-open":
      case "st-preview-u":
        await stashOpen("st1");
        if (baseName === "st-preview-u") st.selectFile("src/test/java/settlement/mock/MockPaymentChannel.java");
        return;
      case "st-collide":
      case "st-collide-over":
      case "st-collide-keep":
      case "st-restoring":
      case "st-restored":
      case "st-restored-part":
      case "st-failed":
        await toGroups();
        st.openDialog({ scope: "group", gid: cld.G_FEE });
        await st.save();
        // the file was changed again after the stash: taking it back collides
        state.status = [...state.status, { path: "src/main/resources/application-prod.yml", status: "modified", status_code: "modified", prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] }];
        await wc.refresh(path, { quiet: true });
        pod.clear("st-undo");
        await st.openTab("stash", st.list[0]?.id);
        await sleep(200);
        await st.getBack(st.list[0].id, baseName === "st-collide-keep");
        if (baseName === "st-collide-over") for (const f of st.collided) st.choices[f.path] = "overwrite";
        if (baseName === "st-restoring" || baseName === "st-failed" || baseName === "st-restored" || baseName === "st-restored-part") {
          await sleep(120);
          if (st.step === "confirm") void st.runApply();
        }
        return;
      case "st-delete":
        await stashOpen("st1");
        st.askDelete(st.list[0]);
        return;
      case "st-more":
        await wsReady();
        await click("button[title='更多']");
        return;
      case "st-tm":
        await wsReady();
        await tm.openDrawer({});
        return;
      default:
        await toGroups();
        return;
    }
  }
  void SRC;
  switch (baseName) {
    case "pod-quiet":
      await loaded();
      pod.freeze(true);
      pod.forceQuiet();
      break;
    case "pod-message":
      await loaded();
      pod.freeze(true);
      pod.result({ tone: "ok", title: "已加入 1 个文件", sub: "提交时会一起上传" });
      break;
    case "pod-task":
      await loaded();
      pod.freeze(true);
      pod.progress(pod.task({ title: "正在更新到 r4826", sub: "已更新 17 个文件", buttons: [{ label: "取消", kind: "secondary", run: () => undefined }] }), 62);
      break;
    case "pod-undo": {
      await loaded();
      pod.freeze(true);
      const id = pod.undo({ title: "已还原 3 个文件", onUndo: () => undefined, onView: () => undefined });
      const e = pod.entries.find((x) => x.id === id);
      if (e?.undo) e.undo.remaining = e.undo.total * 0.7;
      break;
    }
    case "pod-two":
      await loaded();
      pod.freeze(true);
      pod.check({
        title: "提交前检查还有 4 处提醒",
        line2: "当前定位：SettlementFeeCalculator.java 第 31 行",
        buttons: [
          { label: "重新检查", kind: "secondary", run: () => undefined },
          { label: "查看全部提醒", kind: "primary", run: () => undefined },
        ],
        closable: true,
      });
      break;
    case "pod-fail":
      await loaded();
      pod.freeze(true);
      pod.result({ tone: "err", title: "更新失败：没能连接服务器", sub: "工作副本没有变化", buttons: [{ label: "查看原因", kind: "secondary", run: () => undefined }, { label: "重试", kind: "primary", run: () => undefined }] });
      break;
    case "pod-past":
      await loaded();
      pod.freeze(true);
      pod.past({ title: "正在看 14:30 还原前的样子", sub: "工作副本没有变化" });
      break;
    case "pod-bg": {
      await loaded();
      pod.freeze(true);
      pod.task({ id: "bg-update", wcPath: fx.workspaces[1].path, title: "正在更新到 r3918", sideText: "正在更新到 r3918", progress: null });
      break;
    }
    case "pod-commit":
      await go("/commit");
      await loaded();
      pod.freeze(true);
      break;
    case "conflict-view":
      await go("/conflict");
      break;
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
    case "ws-update-failed":
    case "ws-update-detail":
      await loaded();
      await wc.runUpdate(path);
      if (baseName === "ws-update-detail" && wc.updateFail) wc.updateFail.open = true;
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
    case "ws-props":
    case "ws-props-mixed": {
      await loaded();
      const f = baseName === "ws-props" ? "." : fx.F_MAPPER;
      view.selected = [f];
      view.focus = f;
      break;
    }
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
    case "commit-server-message":
    case "commit-post-warning":
      await router.replace("/commit");
      await loaded();
      cs.focus = fx.F_RATE;
      if (baseName === "commit-history") {
        await waitFor(() => document.querySelector(".hist-btn:not(.dis)"));
        (document.querySelector(".hist-btn") as HTMLElement | null)?.click();
      } else if (baseName === "commit-success" || baseName === "commit-server-message" || baseName === "commit-post-warning") {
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
      await waitFor(() => document.querySelector(".h2-log .h2-lg"));
      await sleep(200);
      document.querySelector(".h2-scroll")?.scrollTo({ top: 1e6 });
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
    case "history-binary":
    case "history-copied":
      hs.mode = "diff";
      hs.days = 0;
      hs.selected = baseName === "history-binary" ? BIN_REV : COPY_REV;
      await router.replace("/history");
      break;
    case "history-author-menu":
    case "history-range":
    case "history-range-set": {
      hs.mode = "diff";
      if (baseName === "history-range-set") {
        hs.days = -1;
        hs.from = "2026-12-05";
        hs.to = "2026-12-12";
      }
      await router.replace("/history");
      await waitFor(() => document.querySelector(".h2-log .h2-lg"));
      await sleep(200);
      const chips = document.querySelectorAll<HTMLElement>(".h2-bar .h2-fm .chip");
      if (baseName === "history-author-menu") chips[1]?.click();
      else if (baseName === "history-range") {
        chips[2]?.click();
        await sleep(60);
        const items = document.querySelectorAll<HTMLElement>(".h2-fm .menu-pop .side-menu-item");
        items[items.length - 1]?.click();
        await sleep(60);
        const [from, to] = document.querySelectorAll<HTMLInputElement>(".h2-range input");
        for (const [el, v] of [[from, "2026-12-05"], [to, "2026-12-12"]] as const) {
          el.value = v;
          el.dispatchEvent(new Event("input", { bubbles: true }));
        }
      }
      break;
    }
    case "history-path":
    case "history-path-small":
      hs.mode = "diff";
      await router.replace({ name: "history", query: { path: fx.F_CLEARING } });
      break;
    case "history-path-long":
      hs.mode = "diff";
      await router.replace({ name: "history", query: { path: fx.F_CONFLICT } });
      break;
    // ---- 时光机（tm-*） ----
    case "tm-undo-revert":
    case "tm-undo-delete":
    case "tm-undo-50mb":
    case "tm-undo-update":
    case "tm-undo-conflict-whole": {
      await loaded();
      pod.freeze(true);
      const shrink = () => {
        const e = pod.entries.find((x) => x.undo);
        if (e?.undo) e.undo.remaining = e.undo.total * 0.7;
      };
      if (baseName === "tm-undo-revert") {
        view.confirm = { kind: "revert", files: [fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER], busy: false };
        await sleep(60);
        await clickText("还原", ".dlg-f");
      } else if (baseName === "tm-undo-update") {
        await wc.runUpdate(path);
      } else if (baseName === "tm-undo-conflict-whole") {
        await openConflict(cfd.CF_HANDLER);
        await cf.resolveWhole(path, cfd.CF_HANDLER, "theirs-full");
      } else {
        view.confirm = { kind: "delete", files: baseName === "tm-undo-50mb" ? [fx.F_UNTRACKED2, "tmp/settle-dump-1219.hprof"] : [fx.F_UNTRACKED, fx.F_UNTRACKED2], busy: false };
        await sleep(60);
        await clickText(plat("移到回收站"), ".dlg-f");
      }
      await waitFor(() => pod.entries.some((x) => x.undo));
      shrink();
      break;
    }
    case "tm-update-conflict":
      await loaded();
      pod.freeze(true);
      await wc.runUpdate(path);
      break;
    case "tm-restored": {
      // 还原 3 个文件 → 状态舱撤销 → 行回来（浅绿底，3 秒内）
      await loaded();
      pod.freeze(true);
      view.confirm = { kind: "revert", files: [fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER], busy: false };
      await sleep(60);
      await clickText("还原", ".dlg-f");
      await waitFor(() => pod.entries.some((x) => x.undo));
      await sleep(500);
      pod.entries.find((x) => x.undo)?.undo?.onUndo();
      await waitFor(() => Object.keys(tm.marks).length > 0);
      break;
    }
    case "tm-revert-confirm":
    case "tm-revert-snapfail":
      await loaded();
      view.selected = [fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER];
      view.focus = fx.F_CLEARING;
      view.confirm = { kind: "revert", files: [fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER], busy: false };
      if (baseName === "tm-revert-snapfail") {
        await sleep(80);
        await clickText("还原", ".dlg-f");
      }
      break;
    case "tm-delete-confirm":
    case "tm-delete-snapfail":
    case "tm-delete-50mb":
      await loaded();
      view.confirm = { kind: "delete", files: baseName === "tm-delete-50mb" ? [fx.F_UNTRACKED, fx.F_UNTRACKED2, "tmp/settle-dump-1219.hprof"] : [fx.F_UNTRACKED, fx.F_UNTRACKED2], busy: false };
      if (baseName === "tm-delete-snapfail") {
        await sleep(80);
        await clickText(plat("移到回收站"), ".dlg-f");
      }
      break;
    case "tm-cf-theirs":
    case "tm-cf-theirs-snapfail": {
      await openConflict(cfd.CF_HANDLER);
      const st = cf.get(path, cfd.CF_HANDLER)!;
      cf.choose(st, 0, "mine");
      await sleep(60);
      (document.querySelector(".cf-menu-btn") as HTMLElement | null)?.click();
      await sleep(60);
      ([...document.querySelectorAll(".dd-item")].find((e) => e.textContent?.includes("整个文件用服务器的")) as HTMLElement | undefined)?.click();
      if (baseName.endsWith("snapfail")) {
        await sleep(100);
        await clickText("确认覆盖整个文件", ".dlg-f");
      }
      break;
    }
    case "tm-cf-tree":
    case "tm-cf-tree-snapfail":
      await openConflict(cfd.CF_TREE);
      cf.get(path, cfd.CF_TREE)!.treeChoice = "accept_delete";
      await sleep(60);
      (document.querySelector(".cf-tree .cf-foot .btn.pri") as HTMLElement | null)?.click();
      if (baseName.endsWith("snapfail")) {
        await sleep(100);
        await clickText("确认移到", ".dlg-f");
      }
      break;
    case "tm-cf-bin":
      await openConflict(cfd.CF_BIN);
      cf.get(path, cfd.CF_BIN)!.binChoice = "theirs";
      await sleep(60);
      (document.querySelector(".cf-bin .cf-foot .btn.pri") as HTMLElement | null)?.click();
      break;
    case "tm-cf-done":
      await loaded();
      for (const f of cfd.CF_ALL) cf.resolvedTags[`${path}\u0000${f}`] = "已解决";
      cf.done = { path, total: 5 };
      await router.replace({ name: "conflict" });
      break;
    case "tm-list":
    case "tm-empty":
    case "tm-search-empty":
    case "tm-preview":
    case "tm-preview-now":
    case "tm-preview-u":
    case "tm-unsaved":
    case "tm-confirm":
    case "tm-confirm-u":
    case "tm-collide":
    case "tm-collide-over":
    case "tm-restoring":
    case "tm-failed":
    case "tm-partial":
    case "tm-delete":
    case "tm-upd-blocked":
    case "tm-upd-confirm":
    case "tm-upd-running":
    case "tm-upd-failed":
    case "tm-upd-done": {
      await loaded();
      pod.freeze(true);
      const open = (snapId?: string, step?: "confirm" | "undo") => tm.openDrawer({ snapId, step });
      switch (baseName) {
        case "tm-list":
        case "tm-empty":
          await open();
          break;
        case "tm-search-empty":
          await open();
          tm.query = "Gateway";
          break;
        case "tm-preview":
          await open("s1430");
          break;
        case "tm-preview-now":
          await open("s1042");
          tm.setMode("current");
          break;
        case "tm-preview-u":
          await open("s1105");
          break;
        case "tm-unsaved":
          await open("s1512");
          tm.selectFile("tmp/settle-dump-1219.hprof");
          break;
        case "tm-confirm":
        case "tm-failed":
        case "tm-partial":
        case "tm-restoring":
          await open("s1430", "confirm");
          if (baseName !== "tm-confirm") {
            await sleep(120);
            void tm.doRestore();
            await sleep(baseName === "tm-restoring" ? 60 : 500);
          }
          break;
        case "tm-confirm-u":
          await open("s1105", "confirm");
          break;
        case "tm-collide":
        case "tm-collide-over":
          await open("s1042", "confirm");
          if (baseName === "tm-collide-over") tm.choices[fx.F_CLEARING] = "overwrite";
          break;
        case "tm-delete":
          await open("s1105");
          tm.askDelete(tm.list.find((x) => x.id === "s1105")!);
          break;
        case "tm-upd-blocked":
        case "tm-upd-confirm":
        case "tm-upd-running":
        case "tm-upd-failed":
        case "tm-upd-done": {
          if (baseName === "tm-upd-blocked") {
            await open("s1405");
          } else {
            state.status = state.status.filter((x) => (x.conflict_kinds?.length ?? 0) === 0);
            await wc.refresh(path);
            await open("s1405", baseName === "tm-upd-confirm" ? "undo" : undefined);
          }
          if (baseName === "tm-upd-blocked") tm.goUndo();
          if (["tm-upd-running", "tm-upd-failed", "tm-upd-done"].includes(baseName)) {
            void tm.doUndoUpdate();
            await sleep(baseName === "tm-upd-running" ? 80 : 700);
          }
          break;
        }
      }
      break;
    }
    case "tm-settings":
    case "tm-settings-clear":
      await router.replace({ name: "settings", query: { section: "snapshots" } });
      await waitFor(() => document.querySelector("#st-snap"));
      if (baseName === "tm-settings-clear") {
        await sleep(200);
        await clickText("清空时光机", "#st-snap");
      }
      break;
    case "conflict-entry":
      await loaded();
      await wc.runUpdate(path);
      break;
    case "conflict-text":
    case "conflict-base":
    case "conflict-manual":
    case "conflict-ready":
    case "conflict-saving":
    case "conflict-save-failed":
    case "conflict-menu":
    case "conflict-confirm-theirs": {
      await openConflict(cfd.CF_HANDLER);
      const st = cf.get(path, cfd.CF_HANDLER)!;
      const edited = "summary.setRetryable(!ctx.isClosed() && ctx.attemptCount() < maxRetryCount);\nsummary.setRemark(\"渠道对账金额差异超限，待人工复核\");";
      cf.choose(st, 0, "mine");
      if (baseName === "conflict-base") cf.toggleBase(st, 1);
      if (baseName === "conflict-manual") {
        cf.beginEdit(st, 1);
        st.editing!.text = edited;
      }
      if (["conflict-ready", "conflict-saving", "conflict-save-failed"].includes(baseName)) {
        cf.beginEdit(st, 1);
        st.editing!.text = edited;
        cf.finishEdit(st);
        if (baseName !== "conflict-ready") void cf.saveBlocks(path, cfd.CF_HANDLER);
      }
      if (baseName === "conflict-menu" || baseName === "conflict-confirm-theirs") {
        await sleep(60);
        (document.querySelector(".cf-menu-btn") as HTMLElement | null)?.click();
        if (baseName === "conflict-confirm-theirs") {
          await sleep(60);
          const item = [...document.querySelectorAll(".dd-item")].find((e) => e.textContent?.includes("整个文件用服务器的")) as HTMLElement | undefined;
          item?.click();
        }
      }
      break;
    }
    case "conflict-single":
      await openConflict(cfd.CF_RATE);
      break;
    case "cf2-many": {
      // 11 blocks, 7 chosen: the collapsed blocks and the "7 / 11" progress of the status pod.
      await openConflict(cfd.CF_HANDLER);
      const st = cf.get(path, cfd.CF_HANDLER)!;
      (["mine", "theirs", "both", "mine", "mine", "theirs", "mine"] as const).forEach((m, i) => cf.choose(st, i, m));
      st.current = 7;
      break;
    }
    case "cf2-solved":
      // Resolve the first file through the page itself: it stays in the list, struck through, and the page moves on.
      await openConflict(cfd.CF_HANDLER);
      await cf.resolveWhole(path, cfd.CF_HANDLER, "theirs-full");
      await waitFor(() => cf.get(path, cfd.CF_RATE)?.phase === "ready");
      break;
    case "conflict-prop": {
      await openConflict(cfd.CF_DIR);
      const st = cf.get(path, cfd.CF_DIR)!;
      st.props["svn:ignore"] = { pick: "manual", value: "build\n*.log\ndist" };
      break;
    }
    case "conflict-tree":
    case "conflict-tree-confirm":
    case "conflict-tree-small":
      await openConflict(cfd.CF_TREE);
      if (baseName === "conflict-tree-confirm") {
        const st = cf.get(path, cfd.CF_TREE)!;
        st.treeChoice = "accept_delete";
        await sleep(60);
        (document.querySelector(".cf-tree .cf-foot .btn.pri") as HTMLElement | null)?.click();
      }
      break;
    case "conflict-binary": {
      await openConflict(cfd.CF_BIN);
      cf.get(path, cfd.CF_BIN)!.binChoice = "mine";
      break;
    }
    case "conflict-done":
      await loaded();
      for (const f of cfd.CF_ALL) cf.resolvedTags[`${path}\u0000${f}`] = "已解决";
      cf.done = { path, total: 5 };
      await router.replace({ name: "conflict" });
      break;
    case "commit-conflict-link":
    case "cm2-nothing":
    case "cm2-clean":
      await router.replace("/commit");
      await loaded();
      break;
    case "precommit-checking":
    case "precommit-review":
    case "precommit-processed":
    case "precommit-many":
    case "precommit-one":
    case "precommit-locate":
    case "precommit-confirm":
    case "precommit-failed": {
      await router.replace("/commit");
      await loaded();
      cs.focus = baseName === "precommit-one" ? fx.F_RATE : fx.F_CLEARING;
      if (baseName === "precommit-many") cs.setUnchecked(path, [fx.F_MAPPER]);
      await clickSubmit();
      if (baseName === "precommit-checking" || baseName === "precommit-failed") break;
      await waitFor(() => document.querySelector(".pk-card"));
      const press = async (sel: string, text: string, scope?: string) => {
        const root = scope ? [...document.querySelectorAll(scope)].find((e) => e.textContent?.includes("ClearingRuleService")) : document;
        const el = [...(root ?? document).querySelectorAll(sel)].find((e) => e.textContent?.includes(text)) as HTMLElement | undefined;
        el?.click();
        await sleep(260);
      };
      if (baseName === "precommit-processed") {
        await press(".pk-card .btn", "取消勾选");
        await press(".pk-card .btn", "加入");
      } else if (baseName === "precommit-locate") {
        await press(".pk-link", "查看位置", ".pk-card");
        await sleep(500);
      } else if (baseName === "precommit-confirm") {
        await press(".pk-mf .btn", "仍要提交");
      }
      break;
    }
    case "ws2-multi":
      await loaded();
      view.multiMode = true;
      view.selected = [fx.F_CLEARING, fx.F_RATE, fx.F_MAPPER];
      view.focus = fx.F_RATE;
      break;
    case "ws2-multi-untracked":
      await loaded();
      view.multiMode = true;
      view.selected = [fx.F_UNTRACKED, fx.F_CLEARING];
      view.focus = fx.F_CLEARING;
      break;
    case "ws2-search":
      await loaded();
      view.search = "Settlement";
      break;
    case "ws2-search-empty":
      await loaded();
      view.search = "PaymentGateway";
      break;
    case "ws2-filter":
      await loaded();
      view.filter = "modified";
      break;
    case "ws2-fold":
      await loaded();
      view.fold = { modified: true };
      break;
    case "ws2-untracked":
    case "ws2-missing":
    case "ws2-conflict":
    case "ws2-added": {
      await loaded();
      const f = baseName === "ws2-untracked" ? fx.F_UNTRACKED : baseName === "ws2-missing" ? fx.F_MISSING : baseName === "ws2-conflict" ? fx.F_CONFLICT : fx.F_REFUND;
      view.selected = [f];
      view.focus = f;
      break;
    }
    case "ws2-inline":
      await loaded();
      view.diffMode = "inline";
      break;
    case "ws2-add-confirm":
      await loaded();
      view.selected = [fx.F_UNTRACKED];
      view.focus = fx.F_UNTRACKED;
      view.confirm = { kind: "add", files: [fx.F_UNTRACKED], busy: false };
      break;
    case "ws2-cleanup-confirm":
      await loaded();
      view.confirm = { kind: "cleanup", files: [], busy: false };
      break;
    case "ws2-more-menu":
      await loaded();
      await waitFor(() => document.querySelector(".ws-bar .btn.icon, .ws-bar .btn.ic"));
      await sleep(80);
      (document.querySelector(".ws-bar .btn.ic") as HTMLElement | null)?.click();
      break;
    case "ws2-ctx":
    case "ws2-ctx-untracked": {
      await loaded();
      await waitFor(() => document.querySelector(".ws-row"));
      await sleep(100);
      const key = baseName === "ws2-ctx" ? "SettlementBillMapper" : "local_reconcile_sample";
      const row = [...document.querySelectorAll(".ws-row")].find((r) => r.textContent?.includes(key)) as HTMLElement | undefined;
      if (row) {
        const r = row.getBoundingClientRect();
        row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 200, clientY: r.top + 15 }));
      }
      break;
    }
    case "ws2-revert-run":
      await loaded();
      view.selected = [fx.F_CLEARING, fx.F_RATE];
      view.focus = fx.F_CLEARING;
      view.confirm = { kind: "revert", files: [fx.F_CLEARING, fx.F_RATE], busy: false };
      await sleep(300);
      (document.querySelector(".dlg-f .btn.red") as HTMLElement | null)?.click();
      break;
    case "ws-context-menu": {
      await loaded();
      await waitFor(() => document.querySelector(".ws-row"));
      await sleep(100);
      const row = [...document.querySelectorAll(".ws-row")].find((r) => r.textContent?.includes("SettlementBillMapper")) as HTMLElement | undefined;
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
  if (scenarioName.startsWith("settings") || scenarioName.startsWith("au-set") || scenarioName.startsWith("set2-settings")) await router.replace("/settings");
  await boot(router);
  if (scenarioName.startsWith("srv-")) {
    await runServerScenario(router, baseName);
    return;
  }
  await runPageScenario(router);
  if (baseName.startsWith("settings-account")) {
    await waitFor(() => Array.from(document.querySelectorAll("button")).some((b) => b.textContent?.includes("管理…")));
    document.querySelector(".st-count")?.scrollIntoView({ block: "center" });
  }
  if (baseName === "settings-accounts-manage" || baseName === "settings-account-remove-confirm") {
    await clickText("管理…");
  }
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
    case "set2-setup-manual-bad":
    case "set2-setup-done":
      await clickText("手动指定");
      break;
    case "set2-setup-win-again":
      await clickText("重新检测");
      break;
    case "set2-welcome-bad":
      await clickText("打开本地工作副本");
      break;
    case "set2-checkout-failed":
      ui.openCheckout();
      ui.checkout.url = "svn://repo.internal/commerce/order-gateway/trunk";
      ui.checkout.dest = "/Users/linzhiyuan/Workspace/order-gateway";
      await sleep(260);
      await clickText("检出", ".dlg-f");
      break;
    case "set2-checkout-rev":
      ui.openCheckout();
      ui.checkout.url = "svn://repo.internal/commerce/order-gateway/trunk";
      ui.checkout.dest = "/Users/linzhiyuan/Workspace/order-gateway";
      ui.checkout.revMode = "rev";
      ui.checkout.rev = "4790";
      break;
    case "set2-checkout-cancelling":
      ui.openCheckout();
      ui.checkout.url = "svn://repo.internal/commerce/order-gateway/trunk";
      ui.checkout.dest = "/Users/linzhiyuan/Workspace/order-gateway";
      ui.checkout.phase = "cancelling";
      ui.checkout.filesDone = 148;
      break;
    case "set2-login-error":
      ui.auth.server = "https://svn.yunhe-tech.cn:443";
      ui.auth.realm = "Yunhe Subversion Repository";
      ui.auth.username = "linzhiyuan";
      ui.auth.password = "••••••••";
      ui.auth.error = "用户名或密码错误";
      ui.auth.open = true;
      break;
    case "set2-cert-mismatch":
      ui.cert.info = { host: "https://10.20.8.14", subject: "svn.yunhe-internal.local", fingerprint: "3B:9F:41:0C:7E:A2:55:D8:19:6B:E0:44:C3:7A:2F:91:08:BD:6E:52", fingerprint_algo: "SHA-1", valid_from: "2025-03-01", valid_until: "2027-02-28", issuer: "Yunhe IT Internal CA", failures: ["unknown-ca", "cn-mismatch"] };
      ui.cert.open = true;
      break;
    case "set2-settings-detecting":
      await waitFor(() => document.querySelector(".st-row.foot"));
      await clickText("重新检测", ".st-row.foot");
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
    case "login-repo":
    case "login-add":
      await router.replace("/repo");
      break;
    case "login":
    case "login-saved":
    case "cert": {
      const path = fx.workspaces[0].path;
      void runWithAuth((c) => svnUpdate(path, c)).catch(() => undefined);
      for (let i = 0; i < 100 && !ui.auth.open && !ui.cert.open; i++) await sleep(20);
      await sleep(30);
      if (scenarioName === "login" || scenarioName === "login-saved") {
        if (scenarioName === "login") ui.auth.username = "linzhiyuan";
        ui.auth.password = "••••••••••••";
        document.getElementById("auth-pass")?.focus();
      }
      break;
    }
  }
}
