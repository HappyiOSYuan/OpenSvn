import { defineStore } from "pinia";
import { computed, ref } from "vue";
import type { Router } from "vue-router";
import { addUp, byPriority } from "../../electron/notifyLogic";
import { DEFAULT_NOTIFY_PREFS, type IncomingItem, type NotifyPrefs, type NotifySnapshot } from "../api/notifyTypes";
import { useHistoryStore } from "./history";
import { usePodStore } from "./pod";
import { useUptoStore } from "./upto";
import { useWorkspaceStore } from "./workspace";
import { t } from "../i18n";

/**
 * 新提交通知在页面这一侧：设置、右上角轻提示里的条目、点通知或「查看」跳到历史页。
 * 轮询和系统通知在主进程（electron/notify.ts）。
 */
export const useIncomingStore = defineStore("incoming", () => {
  const prefs = ref<NotifyPrefs>({ ...DEFAULT_NOTIFY_PREFS });
  const supported = ref(true);
  const lastError = ref("");
  const platform = ref<"mac" | "win">("mac");
  const items = ref<IncomingItem[]>([]);
  let router: Router | null = null;
  // The sidebar's way of switching copies: it asks first when conflict choices are unsaved.
  let switchTo: ((path: string, then: () => void) => void) | null = null;

  const ws = useWorkspaceStore();
  const bridge = () => window.opensvn?.notify;

  function apply(s: NotifySnapshot) {
    prefs.value = s.prefs;
    supported.value = s.supported;
    lastError.value = s.lastError;
    platform.value = s.platform;
    if (!s.prefs.enabled) items.value = [];
  }

  async function init(r: Router) {
    const b = bridge();
    if (!b || router) return;
    router = r;
    b.onState(apply);
    b.onItems(add);
    b.onOpen((o) => void view(o.path, o.revision));
    apply(await b.getState());
    // The window was opened by clicking a notification.
    const open = await b.takeOpen();
    if (open) void view(open.path, open.revision);
  }

  function add(next: IncomingItem[]) {
    const map = new Map(items.value.map((i) => [i.key, i]));
    for (const i of next) {
      map.set(i.key, addUp(map.get(i.key), i));
      // The sidebar and pod numbers follow (the server was reachable a moment ago).
      void ws.refreshMeta(i.path);
    }
    items.value = byPriority([...map.values()]);
  }

  const useSwitcher = (fn: typeof switchTo) => (switchTo = fn);
  function select(path: string, then: () => void) {
    if (switchTo) return switchTo(path, then);
    ws.select(path);
    then();
  }

  const dismiss = (key: string) => (items.value = items.value.filter((i) => i.key !== key));
  const clear = () => (items.value = []);

  /** The history page of that working copy, at that revision. */
  async function view(path: string, revision: number) {
    if (!path) return;
    // A window that just opened is still loading its list.
    for (let n = 0; n < 100 && !ws.loaded; n++) await new Promise((r) => window.setTimeout(r, 100));
    if (!ws.list.some((w) => w.path === path)) return;
    items.value = items.value.filter((i) => i.path !== path);
    select(path, () => {
      useHistoryStore().resetFilters();
      void router?.push({ name: "history", query: { incoming: String(revision), at: String(Date.now()) } });
    });
  }

  async function update(item: IncomingItem) {
    if (!ws.list.some((w) => w.path === item.path)) return;
    dismiss(item.key);
    select(item.path, () => void router?.push({ name: "workspace" }).then(() => useUptoStore().updateLatest()));
  }

  async function setPrefs(patch: Partial<NotifyPrefs>) {
    // plain values only: a reactive proxy cannot go over the bridge
    const next = await bridge()?.setPrefs(JSON.parse(JSON.stringify(patch)) as Partial<NotifyPrefs>);
    if (next) prefs.value = next;
  }

  const watches = (path: string) => prefs.value.enabled && !prefs.value.off.includes(path);
  const menuHint = (path: string) => (!prefs.value.enabled ? t("通知总开关未开启，点击将同时开启") : watches(path) ? t("已开启，点击关闭该工作副本提醒") : t("已关闭，点击开启该工作副本提醒"));
  const setWatched = (path: string, on: boolean) => setPrefs({ off: on ? prefs.value.off.filter((p) => p !== path) : [...prefs.value.off.filter((p) => p !== path), path] });
  const enabledCount = computed(() => ws.list.filter((w) => !prefs.value.off.includes(w.path)).length);

  /** The sidebar's right-click item: with the master switch off it turns that on as well. */
  async function toggle(path: string, name: string) {
    const on = !watches(path);
    const off = prefs.value.off.filter((p) => p !== path);
    await setPrefs(on ? { enabled: true, off } : { off: [...off, path] });
    const pod = usePodStore();
    pod.result({
      id: "notify-toggle",
      wcPath: null,
      tone: "ok",
      ttl: 4000,
      title: on ? () => t("已开启「{name}」的新提交通知", { name }) : () => t("已关闭「{name}」的新提交通知", { name }),
      buttons: [{ label: () => t("通知设置"), kind: "link", run: () => (pod.clear("notify-toggle"), void router?.push({ name: "settings", query: { section: "notify" } })) }],
    });
  }

  const test = () => bridge()?.test();
  const openSettings = () => bridge()?.openSettings();

  return { prefs, supported, lastError, platform, items, enabledCount, init, dismiss, clear, useSwitcher, view, update, setPrefs, watches, menuHint, setWatched, toggle, test, openSettings };
});
