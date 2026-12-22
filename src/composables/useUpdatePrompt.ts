import { onBeforeUnmount, watch } from "vue";
import { useRoute } from "vue-router";
import { useConflictStore } from "../stores/conflict";
import { useDumpStore } from "../stores/dump";
import { useMergeStore } from "../stores/merge";
import { useScheduleStore } from "../stores/schedule";
import { useUpdaterStore } from "../stores/updater";

const TICK_MS = 100;
/** How long nothing may be in the way before the dialog appears. */
const QUIET_MS = 600;
/** Anything layered over the page: dialogs, review layers, confirm boxes, menus, the launch splash. */
const LAYERS = '.dlg-root, [role="dialog"], [role="alertdialog"], [role="menu"], .menu-pop, .os-splash';
/** Input types one does not type into. */
const NOT_TYPING = new Set(["checkbox", "radio", "button", "submit", "range", "file", "color"]);

const TYPING_MS = 30_000;

function inField(): boolean {
  const el = document.activeElement as HTMLElement | null;
  if (!el) return false;
  if (el instanceof HTMLInputElement) return !NOT_TYPING.has(el.type);
  return el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement || el.isContentEditable;
}

/** "Typing": an input method is composing, or a key went into a text field in the last 30 seconds. */
function useTyping() {
  let lastKey = -Infinity;
  let composing = false;
  const key = () => {
    if (inField()) lastKey = Date.now();
  };
  const start = () => (composing = true);
  const end = () => {
    composing = false;
    lastKey = Date.now();
  };
  const events = [["keydown", key], ["compositionstart", start], ["compositionend", end]] as const;
  for (const [name, fn] of events) document.addEventListener(name, fn, true);
  onBeforeUnmount(() => {
    for (const [name, fn] of events) document.removeEventListener(name, fn, true);
  });
  return () => composing || Date.now() - lastKey < TYPING_MS;
}

/**
 * 新版本弹窗主动弹一次（同一版本只一次，记在更新设置里）。挡着的时候不弹：有弹窗或菜单、正在输入、
 * svn 任务在跑、有没保存的内容、还在环境向导里；都结束并安静 600ms 后再弹。只在等着弹时轮询。
 */
export function useUpdatePrompt() {
  const up = useUpdaterStore();
  const merge = useMergeStore();
  const conflict = useConflictStore();
  const dumps = useDumpStore();
  const schedule = useScheduleStore();
  const route = useRoute();
  const typing = useTyping();

  const due = () => up.prefs.update_popup_prompt && !!up.promptVersion && up.prefs.update_prompted_version !== up.promptVersion;
  const blocked = () =>
    route.name === "setup" ||
    !!up.busyOp ||
    merge.running ||
    conflict.saving ||
    dumps.jobs.some((j) => j.running) ||
    Object.values(schedule.nodes).some((s) => s.run) ||
    typing() ||
    [...document.querySelectorAll(LAYERS)].some((el) => el.getClientRects().length > 0);

  let timer = 0;
  let quietSince = 0;
  function stop() {
    window.clearInterval(timer);
    timer = 0;
  }
  function tick() {
    if (!due()) return stop();
    if (blocked()) {
      quietSince = 0;
      return;
    }
    quietSince ||= Date.now();
    if (Date.now() - quietSince < QUIET_MS) return;
    stop();
    up.popUp();
  }
  watch(
    due,
    (now) => {
      stop();
      quietSince = 0;
      if (now) timer = window.setInterval(tick, TICK_MS);
    },
    { immediate: true },
  );
  // The user got there first (sidebar label): that version needs no popping up any more.
  watch(
    () => up.panelOpen && up.promptVersion,
    (v) => v && up.markPrompted(),
  );
  onBeforeUnmount(stop);
}
