// Demo mode: a fake `window.opensvn.notify` that runs the real rules (electron/notifyLogic.ts) over a
// pretend server. The UI tests drive it through `window.__nc`: commit, poll, click a notification.
import { addOwn, addUp, mergeNotifyPrefs, parseState, runRound, systemNotes, type Backoff, type SystemNote } from "../../electron/notifyLogic";
import { DEFAULT_NOTIFY_PREFS, type IncomingItem, type NotifyBridge, type NotifyOpen, type NotifySnapshot } from "../api/notifyTypes";
import type { SvnLogEntry, WorkspaceEntry } from "../api/types";
import * as fx from "./fixtures";

const ROOT = "svn://repo.internal/commerce";
const ME = "林致远";

export interface NotifyDemo {
  /** Someone commits on the server of one working copy; returns the revision. */
  commit(wc: number, author: string, message: string, opts?: { count?: number; files?: string[]; own?: boolean }): number;
  /** One poll, delivered as toasts (window in front) or system notifications. */
  poll(): Promise<void>;
  foreground: boolean;
  /** System notifications sent. */
  sent: SystemNote[];
  /** Server queries made. */
  asked: number;
  click(i: number): void;
}

declare global {
  interface Window {
    __nc?: NotifyDemo;
  }
}

export function createNotifyMock(workspaces: () => WorkspaceEntry[]) {
  let prefs = { ...DEFAULT_NOTIFY_PREFS, off: [] as string[] };
  const state = parseState(null);
  const backoff = new Map<string, Backoff>();
  const server: Record<string, SvnLogEntry[]> = {};
  const commitsOf = (path: string) => server[path] ?? [];
  let itemsCb: ((items: IncomingItem[]) => void) | null = null;
  let openCb: ((open: NotifyOpen) => void) | null = null;
  const stateCbs = new Set<(s: NotifySnapshot) => void>();
  const unseen = new Map<string, IncomingItem>();
  const snap = (): NotifySnapshot => ({ prefs, supported: true, lastError: "", platform: "mac" });
  const baseOf = (path: string) => workspaces().find((w) => w.path === path)?.revision ?? 0;
  let lastRev = 5000;

  async function round(): Promise<IncomingItem[]> {
    return runRound(workspaces(), prefs, state, backoff, {
      info: async (path) => {
        const w = workspaces().find((x) => x.path === path);
        return w ? { url: w.url ?? "", root: ROOT, revision: w.revision ?? 0 } : null;
      },
      incoming: async (path) => {
        demo.asked++;
        return [...commitsOf(path), ...(path === fx.workspaces[0].path ? fx.incomingLog : [])].filter((c) => c.revision > baseOf(path));
      },
      changed: async (path) => (path === fx.workspaces[0].path ? fx.statusFirst.filter((s) => s.status !== "unversioned").map((s) => s.path) : []),
      accounts: async () => [{ server: "svn://repo.internal:3690", username: ME }],
      busy: () => false,
      editing: () => false,
      now: () => Date.now(),
    });
  }

  const demo: NotifyDemo = {
    commit(i, author, message, opts = {}) {
      const w = workspaces()[i];
      const base = (w.url ?? "").slice(ROOT.length);
      for (let n = 0; n < (opts.count ?? 1); n++) {
        lastRev++;
        (server[w.path] ??= []).unshift({ revision: lastRev, author, message, date: new Date().toISOString(), changed_paths: (opts.files ?? ["README.md"]).map((f) => ({ path: `${base}/${f}`, action: "M" })) } as SvnLogEntry);
        if (opts.own) addOwn(state, ROOT, lastRev);
      }
      return lastRev;
    },
    async poll() {
      const items = await round();
      if (!items.length) return;
      if (demo.foreground) return itemsCb?.(items);
      const merged = items.map((i) => {
        const next = addUp(unseen.get(i.key), i);
        unseen.set(i.key, next);
        return next;
      });
      demo.sent.push(...systemNotes(merged));
    },
    foreground: true,
    sent: [],
    asked: 0,
    click(i) {
      const n = demo.sent[i];
      openCb?.({ path: n.path, revision: n.revision });
    },
  };
  window.__nc = demo;

  const bridge: NotifyBridge = {
    getState: async () => snap(),
    setPrefs: async (patch) => {
      const before = prefs;
      prefs = mergeNotifyPrefs(prefs, patch);
      for (const p of prefs.off) delete state.marks[p];
      if (!prefs.enabled) state.marks = {};
      stateCbs.forEach((cb) => cb(snap()));
      // The real one notes the starting point right away.
      if (prefs.enabled && (!before.enabled || before.off.some((p) => !prefs.off.includes(p)))) await round();
      return prefs;
    },
    test: async () => {
      demo.sent.push({ tag: "test", title: "OpenSvn", body: "这是一条测试通知", path: "", revision: 0 });
    },
    openSettings: async () => {},
    takeOpen: async () => null,
    onState: (cb) => {
      stateCbs.add(cb);
      return () => stateCbs.delete(cb);
    },
    onItems: (cb) => {
      itemsCb = cb;
      return () => (itemsCb = null);
    },
    onOpen: (cb) => {
      openCb = cb;
      return () => (openCb = null);
    },
  };
  return { bridge, commitsOf };
}
