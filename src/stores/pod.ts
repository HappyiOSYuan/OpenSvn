import { defineStore } from "pinia";
import { computed, reactive, ref, shallowRef, watch, type Component } from "vue";
import { readText, type LiveText } from "../i18n";

/**
 * 状态舱（handoff 3.2）的数据层。
 *
 * 其他代码只通过这几个函数和它说话：
 *   pod.task({...})        开始一个进行中的任务（更新、提交、检出、清理……），返回 id
 *   pod.progress(id, ...)  更新任务的进度和副文案
 *   pod.result({...})      结果：失败 / 部分失败 / 需要处理的（persistent）不自动消失，其余 4 秒后回到空闲
 *   pod.undo({...})        撤销形态（10 秒倒计时，悬停暂停）；由时光机 store 接上
 *   pod.past / pod.conflict / pod.check   更高优先级的页面状态（过去时 / 冲突进度 / 提交前检查）
 *   pod.clear(id)          结束一条
 *
 * 空闲形态（空闲展开、安静）不在这里存：没有任何条目时由 StatusPod.vue 按页面和工作副本画出来。
 */

/** 优先级：数字越小越高。低的等高的结束后再回来。 */
export const LEVEL = {
  past: 1, // 过去时（预览快照中）
  conflict: 2, // 冲突进度
  check: 3, // 提交前检查 / 查看位置
  task: 4, // 进行中的任务
  attention: 5, // 需要处理的结果（失败、部分失败、更新后有冲突）
  undo: 6, // 撤销倒计时
  result: 7, // 普通结果
} as const;
export type PodLevel = (typeof LEVEL)[keyof typeof LEVEL];

export type PodTone = "ok" | "warn" | "err" | "info" | "spin" | "past" | "dot" | "scan";

export interface PodButton {
  label: string;
  /** primary = 底深字主按钮；secondary = 白 12% 次按钮；link = 主色字链接按钮 */
  kind?: "primary" | "secondary" | "link";
  icon?: Component;
  run: () => void;
  disabled?: boolean;
}

export interface PodEntry {
  id: string;
  level: PodLevel;
  tone: PodTone;
  /** 自定义图标，缺省按 tone。 */
  icon?: Component;
  title: string;
  /** 副文案（同一行）。 */
  sub?: string;
  /** 两行形态的第二行（「当前定位：…」）；有它就用两行形态。 */
  line2?: string;
  buttons: PodButton[];
  /** 右侧 x。 */
  closable: boolean;
  /** undefined 没有进度条；null 不定进度；0-100 定量进度。 */
  progress?: number | null;
  /** 属于哪个工作副本；缺省 = 属于所有（过去时、冲突页等随页面的）。 */
  wcPath: string | null;
  /** 侧栏后台任务显示的第二行文字，例如「正在更新到 r3918」。 */
  sideText?: string;
  /** 自动消失的毫秒数（从它成为当前显示的那一刻起算）。 */
  ttl?: number;
  undo?: { total: number; remaining: number; onUndo: () => void; onView?: () => void; onDetail?: () => void; /** 主按钮文字，缺省「撤销」（更新是「撤销更新」）。 */ label?: string; /** 链接按钮文字，缺省「查看快照」。 */ viewLabel?: string };
  seq: number;
  onClose?: () => void;
}

/** 传进来的按钮：label 可以是 `() => t(...)`，读出来是当前语言的字符串。 */
export type PodButtonInput = Omit<PodButton, "label"> & { label: LiveText };

export type EntryInput = Partial<Omit<PodEntry, "level" | "seq" | "undo" | "title" | "sub" | "line2" | "sideText" | "buttons">> & {
  title: LiveText;
  sub?: LiveText;
  line2?: LiveText;
  sideText?: LiveText;
  buttons?: PodButtonInput[];
};

/**
 * 文案字段改成「读的时候再翻译」：传 `() => t(...)` 就存函数，读出来是当前语言的字符串，
 * 所以切换语言时已弹出的提示会跟着变；传纯字符串（用户的字、后端原文）就原样保留。
 * 写入（含 Object.assign）同样接受 LiveText。不动 ttl / undo.remaining，倒计时不会重来。
 */
function liveFields<T extends object>(obj: T, names: readonly string[]): T {
  const slots = reactive<Record<string, LiveText | undefined>>({});
  const keep = (v: unknown): LiveText | undefined => (typeof v === "string" || typeof v === "function" ? (v as LiveText) : undefined);
  for (const name of names) {
    slots[name] = keep((obj as Record<string, unknown>)[name]);
    Object.defineProperty(obj, name, {
      enumerable: true,
      configurable: true,
      get: () => (slots[name] === undefined ? undefined : readText(slots[name] as LiveText)),
      set: (v: LiveText | undefined) => {
        slots[name] = keep(v);
      },
    });
  }
  return obj;
}
const isLive = (o: object, name: string) => !!Object.getOwnPropertyDescriptor(o, name)?.get;
function liveButtons(list: PodButtonInput[]): PodButton[] {
  for (const b of list) if (!isLive(b, "label")) liveFields(b, ["label"]);
  return list as unknown as PodButton[];
}

export const usePodStore = defineStore("pod", () => {
  const entries = ref<PodEntry[]>([]);
  let seq = 0;

  // ---- 页面与工作副本（StatusPod.vue 从路由和工作副本 store 写进来）----
  const page = ref<"workspace" | "commit" | "history" | "conflict" | "server" | "repo" | "hidden">("hidden");
  const wcPath = ref<string | null>(null);
  /** 时光机抽屉是否打开（打开时状态舱让开抽屉宽度）。 */
  const drawerOpen = ref(false);
  /** 打开着的弹层数（对话框、审阅层、菜单）。有弹层时不自动安静。 */
  const overlays = ref(0);

  // ---- 安静 / 展开 ----
  const quiet = ref(false);
  const hovered = ref(false);
  const focused = ref(false);
  /** 截图和测试用：冻结所有计时（安静计时、自动消失、撤销倒计时）。 */
  const frozen = ref(false);
  let quietTimer = 0;

  const visible = computed(() =>
    entries.value.filter((e) => e.wcPath === null || e.wcPath === wcPath.value),
  );
  /** 当前要显示的一条：优先级最高的；同级取最新的。 */
  const current = computed<PodEntry | null>(() => {
    let best: PodEntry | null = null;
    // 刚处理完一个冲突文件时，撤销倒计时（10 秒）让冲突进度先退一步；它结束后进度自己回来。
    const undo = visible.value.find((e) => e.level === LEVEL.undo);
    for (const e of visible.value) {
      if (undo && e.level === LEVEL.conflict) continue;
      if (!best || e.level < best.level || (e.level === best.level && e.seq > best.seq)) best = e;
    }
    return best;
  });

  /** 其他工作副本在跑的任务：侧栏色块外圈转、第二行写文字。 */
  const busyByPath = computed(() => {
    const m: Record<string, string> = {};
    for (const e of entries.value) if (e.level === LEVEL.task && e.wcPath) m[e.wcPath] = e.sideText ?? "";
    return m;
  });
  /** 后台失败、等切回去时再显示的工作副本（侧栏徽标变红）。 */
  const failedPaths = computed(() => new Set(entries.value.filter((e) => e.level === LEVEL.attention && e.tone === "err" && e.wcPath).map((e) => e.wcPath as string)));
  /** 过去时：整个窗口褪色。 */
  const isPast = computed(() => entries.value.some((e) => e.level === LEVEL.past && e.tone === "past"));

  function canQuiet() {
    return page.value === "workspace" && !current.value && overlays.value === 0 && !hovered.value && !focused.value;
  }
  /** 展开，并在空闲 delay 毫秒后收成安静。 */
  function poke(delay = 6000) {
    window.clearTimeout(quietTimer);
    quiet.value = false;
    if (frozen.value) return;
    quietTimer = window.setTimeout(() => {
      if (canQuiet()) quiet.value = true;
    }, delay);
  }
  function setHover(on: boolean) {
    hovered.value = on;
    if (on) {
      window.clearTimeout(quietTimer);
      quiet.value = false;
    } else poke(1200);
  }
  function setFocus(on: boolean) {
    focused.value = on;
    if (on) {
      window.clearTimeout(quietTimer);
      quiet.value = false;
    } else poke(1200);
  }
  function forceQuiet() {
    window.clearTimeout(quietTimer);
    quiet.value = true;
  }
  function freeze(on: boolean) {
    frozen.value = on;
    if (on) window.clearTimeout(quietTimer);
  }
  function pushOverlay() {
    overlays.value++;
    window.clearTimeout(quietTimer);
    quiet.value = false;
  }
  function popOverlay() {
    overlays.value = Math.max(0, overlays.value - 1);
    poke();
  }

  // ---- 条目 ----
  function add(level: PodLevel, tone: PodTone, o: EntryInput): string {
    const id = o.id ?? `pod-${++seq}`;
    const prev = entries.value.findIndex((e) => e.id === id);
    const entry: PodEntry = {
      id,
      level,
      tone,
      icon: o.icon,
      title: o.title as string,
      sub: o.sub as string | undefined,
      line2: o.line2 as string | undefined,
      buttons: [],
      closable: o.closable ?? false,
      progress: o.progress,
      wcPath: o.wcPath === undefined ? wcPath.value : o.wcPath,
      sideText: o.sideText as string | undefined,
      ttl: o.ttl,
      seq: ++seq,
      onClose: o.onClose,
    };
    liveFields(entry, ["title", "sub", "line2", "sideText"]);
    const held = shallowRef<PodButton[]>(liveButtons(o.buttons ?? []));
    Object.defineProperty(entry, "buttons", {
      enumerable: true,
      configurable: true,
      get: () => held.value,
      set: (list: PodButtonInput[]) => {
        held.value = liveButtons(list ?? []);
      },
    });
    if (prev >= 0) entries.value.splice(prev, 1, entry);
    else entries.value.push(entry);
    return id;
  }

  /** 在撤销倒计时里开始任何新的写操作：撤销窗口立即结束（快照留在时光机里）。 */
  function endUndo() {
    entries.value = entries.value.filter((e) => e.level !== LEVEL.undo);
  }

  function task(o: EntryInput): string {
    endUndo();
    return add(LEVEL.task, "spin", { progress: null, ...o });
  }
  function progress(id: string, value: number | null, sub?: LiveText) {
    const e = entries.value.find((x) => x.id === id);
    if (!e) return;
    e.progress = value;
    if (sub !== undefined) (e as unknown as { sub: LiveText }).sub = sub;
  }

  /** 结果。persistent（失败、部分失败、更新后有冲突）不自动消失，带 x；其余 4 秒后回到空闲。 */
  function result(o: EntryInput & { tone?: "ok" | "warn" | "err" | "info"; persistent?: boolean }): string | null {
    const tone = o.tone ?? "ok";
    const persistent = o.persistent ?? tone !== "ok";
    // 其他工作副本的普通结果不弹，只更新徽标；要处理的结果留着，切回去时显示。
    if (o.wcPath && o.wcPath !== wcPath.value && !persistent) return null;
    return add(persistent ? LEVEL.attention : LEVEL.result, tone, {
      closable: persistent,
      ttl: persistent ? undefined : 4000,
      ...o,
    });
  }

  function undo(o: EntryInput & { seconds?: number; label?: LiveText; viewLabel?: LiveText; onUndo: () => void; onView?: () => void; onDetail?: () => void }): string {
    endUndo();
    const total = (o.seconds ?? 10) * 1000;
    const id = add(LEVEL.undo, "ok", { closable: true, ...o });
    const e = entries.value.find((x) => x.id === id);
    if (e) e.undo = liveFields({ total, remaining: total, onUndo: o.onUndo, onView: o.onView, onDetail: o.onDetail, label: o.label as string | undefined, viewLabel: o.viewLabel as string | undefined }, ["label", "viewLabel"]);
    return id;
  }

  function past(o: EntryInput): string {
    return add(LEVEL.past, "past", { wcPath: null, ...o });
  }
  /** 预览贮藏：和过去时同级，但窗口不褪色（贮藏不是过去）。 */
  function view(o: EntryInput): string {
    return add(LEVEL.past, "dot", { wcPath: null, ...o });
  }
  function conflict(o: EntryInput & { tone?: PodTone }): string {
    return add(LEVEL.conflict, o.tone ?? "dot", { wcPath: null, ...o });
  }
  function check(o: EntryInput & { tone?: PodTone }): string {
    return add(LEVEL.check, o.tone ?? "scan", { ...o });
  }

  function clear(id: string) {
    const e = entries.value.find((x) => x.id === id);
    if (!e) return;
    entries.value = entries.value.filter((x) => x.id !== id);
    e.onClose?.();
  }
  /** 清掉某个工作副本的全部条目（工作副本被移除时）。 */
  function clearWc(path: string) {
    entries.value = entries.value.filter((e) => e.wcPath !== path);
  }
  function clearAll() {
    entries.value = [];
  }

  // 自动消失 / 撤销倒计时：计时从「成为当前显示」那一刻起；被更高优先级盖住就重来。
  let ttlTimer = 0;
  let tick = 0;
  const hoverPause = computed(() => hovered.value || focused.value);
  watch(
    () => current.value?.id,
    () => {
      window.clearTimeout(ttlTimer);
      window.clearInterval(tick);
      const c = current.value;
      if (!c || frozen.value) return;
      if (c.ttl) ttlTimer = window.setTimeout(() => clear(c.id), c.ttl);
      if (c.undo) {
        c.undo.remaining = c.undo.total;
        tick = window.setInterval(() => {
          if (hoverPause.value || frozen.value) return;
          const e = entries.value.find((x) => x.id === c.id);
          if (!e?.undo) return;
          e.undo.remaining -= 250;
          if (e.undo.remaining <= 0) clear(e.id);
        }, 250);
      }
    },
    { flush: "sync" },
  );

  // 任何状态变化都展开，空闲 6 秒后（只在工作区页）安静。
  watch([() => current.value?.id, page, wcPath, () => current.value?.title], () => poke(), { flush: "post" });

  return {
    entries,
    current,
    visible,
    busyByPath,
    failedPaths,
    isPast,
    page,
    wcPath,
    drawerOpen,
    overlays,
    quiet,
    hovered,
    focused,
    frozen,
    add,
    task,
    progress,
    result,
    undo,
    past,
    view,
    conflict,
    check,
    clear,
    clearWc,
    clearAll,
    endUndo,
    poke,
    setHover,
    setFocus,
    forceQuiet,
    freeze,
    pushOverlay,
    popOverlay,
  };
});
