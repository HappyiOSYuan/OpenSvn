import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { changelistAdd, changelistCreate, changelistDelete, changelistList, changelistRemove, changelistRename, toCommandError } from "../api/svn";
import type { ChangelistInfo, ChangelistSkipped, SvnStatus } from "../api/types";
import { usePodStore } from "./pod";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { t } from "../i18n";
import { clauses, listText } from "../i18n";

export type ClView = "status" | "group";
export type ClWhy = "directory" | "unversioned";

const VIEW_KEY = "opensvn.clView.";
export const MAX_NAME = 40;

/** 为什么放不进分组：目录、未跟踪文件（和后端 changelist_add 的 skipped 一致）。 */
export const WHY_TEXT: Record<ClWhy, string> = {
  get directory() {
    return t("svn 的分组只能放文件");
  },
  get unversioned() {
    return t("要先加入版本控制");
  },
};

/** 「2 个未跟踪文件、1 个目录」 */
export function skipText(why: ClWhy[]): string {
  const u = why.filter((w) => w === "unversioned").length;
  const d = why.filter((w) => w === "directory").length;
  return listText([u ? t("{n} 个未跟踪文件", { n: u }) : "", d ? t("{n} 个目录", { n: d }) : ""].filter(Boolean));
}
/** 跳过原因的一句说明：有目录时说文件，否则说版本控制。 */
export const whyLine = (why: ClWhy[]) => (why.includes("directory") ? WHY_TEXT.directory : WHY_TEXT.unversioned);

/** 改动分组（svn changelist）：视图、分组列表、新建 / 改名 / 删除、放进 / 移出。 */
export const useClStore = defineStore("changelist", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();

  const path = computed(() => ws.currentPath ?? "");

  // ---- 视图：按状态 / 按分组（按工作副本记住） ----
  const views = ref<Record<string, ClView>>({});
  const view = computed<ClView>({
    get() {
      const p = path.value;
      if (!p) return "status";
      if (!(p in views.value)) views.value[p] = localStorage.getItem(VIEW_KEY + p) === "group" ? "group" : "status";
      return views.value[p];
    },
    set(v) {
      const p = path.value;
      if (!p) return;
      views.value[p] = v;
      localStorage.setItem(VIEW_KEY + p, v);
    },
  });

  // ---- 分组 ----
  const groupsBy = ref<Record<string, ChangelistInfo[]>>({});
  const order = ref<Record<string, string[]>>({});
  const items = computed<SvnStatus[]>(() => wc.snap(path.value)?.items ?? []);

  /** 分组名：新建的在最上，其余按 svn 给的顺序；空分组（只在 OpenSvn 里）也在内。 */
  const names = computed<string[]>(() => {
    const found: string[] = [];
    for (const g of groupsBy.value[path.value] ?? []) if (!found.includes(g.name)) found.push(g.name);
    for (const s of items.value) if (s.changelist && !found.includes(s.changelist)) found.push(s.changelist);
    const ord = order.value[path.value] ?? [];
    const rank = (n: string) => {
      const i = ord.indexOf(n);
      return i >= 0 ? i : ord.length + found.indexOf(n);
    };
    return [...found].sort((a, b) => rank(a) - rank(b));
  });
  const localOnly = (name: string) => !!groupsBy.value[path.value]?.find((g) => g.name === name)?.local_only && !items.value.some((s) => s.changelist === name);
  const filesOf = (name: string) => items.value.filter((s) => s.changelist === name);
  const groupOf = (file: string) => items.value.find((s) => s.path === file)?.changelist ?? null;

  function whyNot(file: string): ClWhy | null {
    const s = items.value.find((x) => x.path === file);
    if (!s) return "unversioned";
    if (s.kind === "dir" || s.path === "." || s.path === "") return "directory";
    if ((s.status_code || s.status) === "unversioned") return "unversioned";
    return null;
  }

  async function load(p = path.value) {
    if (!p) return;
    try {
      const list = await changelistList(p);
      if (path.value === p) groupsBy.value = { ...groupsBy.value, [p]: list };
    } catch {
      /* the groups of the status list still show */
    }
  }
  watch(
    () => [path.value, wc.snap(path.value)?.items] as const,
    () => void load(),
    { immediate: true },
  );

  function promote(name: string) {
    order.value = { ...order.value, [path.value]: [name, ...names.value.filter((n) => n !== name)] };
  }

  // ---- 折叠 ----
  const fold = ref<Record<string, boolean>>({});
  const foldKey = (name: string) => `${path.value}\u0000${name}`;
  const isFolded = (name: string) => !!fold.value[foldKey(name)];
  function toggleFold(name: string, on?: boolean) {
    fold.value = { ...fold.value, [foldKey(name)]: on ?? !fold.value[foldKey(name)] };
  }

  // ---- 放下后的高亮（1.2 秒，再 300ms 褪去） ----
  const flash = ref<Set<string>>(new Set());
  const flashOut = ref<Set<string>>(new Set());
  function flashPaths(paths: string[]) {
    flash.value = new Set([...flash.value, ...paths]);
    window.setTimeout(() => {
      flashOut.value = new Set([...flashOut.value, ...paths]);
      flash.value = new Set([...flash.value].filter((x) => !paths.includes(x)));
      window.setTimeout(() => (flashOut.value = new Set([...flashOut.value].filter((x) => !paths.includes(x)))), 340);
    }, 1200);
  }

  // ---- 新建 / 改名 ----
  interface Edit {
    /** "new" 或被改名的分组 */
    gid: string;
    value: string;
    /** 新建时要一起放进去的文件（拖到「新建分组」或选择器里带来的）。 */
    files: string[];
    skipped: number;
    err: string | null;
  }
  const edit = ref<Edit | null>(null);
  function startNew(files: string[] = [], skipped = 0) {
    edit.value = { gid: "new", value: "", files, skipped, err: null };
  }
  function startRename(name: string) {
    edit.value = { gid: name, value: name, files: [], skipped: 0, err: null };
  }
  function cancelEdit() {
    edit.value = null;
  }

  function nameError(raw: string, self: string | null): string | null {
    const v = raw.trim();
    if (!v) return t("分组名称不能为空");
    if (names.value.some((n) => n === v && n !== self)) return t("已经有叫「{name}」的分组", { name: v });
    return null;
  }

  /** Enter：新建或改名。出错时留在输入框里，红字说明。 */
  async function commitEdit(): Promise<boolean> {
    const e = edit.value;
    const p = path.value;
    if (!e || !p) return false;
    const v = e.value.trim();
    const bad = nameError(v, e.gid === "new" ? null : e.gid);
    if (bad) {
      e.err = bad;
      return false;
    }
    if (e.gid === "new") {
      edit.value = null;
      return e.files.length ? (await createWith(v, e.files, e.skipped)) !== null : createEmpty(v);
    }
    if (v === e.gid) {
      edit.value = null;
      return true;
    }
    try {
      await changelistRename(p, e.gid, v);
    } catch (err) {
      e.err = toCommandError(err).message;
      return false;
    }
    const old = e.gid;
    edit.value = null;
    order.value = { ...order.value, [p]: (order.value[p] ?? names.value).map((n) => (n === old ? v : n)) };
    await after();
    pod.result({ wcPath: p, tone: "ok", title: () => t("已改名为「{name}」", { name: v }), sub: () => t("原来叫「{old}」", { old }) });
    return true;
  }

  async function after() {
    const p = path.value;
    await wc.refresh(p, { quiet: true });
    await load(p);
  }

  async function createEmpty(name: string): Promise<boolean> {
    const p = path.value;
    try {
      await changelistCreate(p, name);
    } catch (err) {
      edit.value = { gid: "new", value: name, files: [], skipped: 0, err: toCommandError(err).message };
      return false;
    }
    promote(name);
    await load(p);
    pod.result({ wcPath: p, tone: "ok", title: () => t("已新建分组「{name}」", { name }), sub: () => t("把文件拖进去，或右键文件选「移到分组…」") });
    return true;
  }

  /** 新建分组并放进文件（拖到「新建分组」、选择器里输入新名称）。 */
  async function createWith(name: string, files: string[], skippedBefore = 0): Promise<boolean | null> {
    const p = path.value;
    try {
      const r = await changelistAdd(p, name, [...files]);
      promote(name);
      await after();
      flashPaths(r.added);
      const skipped = r.skipped.length + skippedBefore;
      pod.result({ wcPath: p, tone: "ok", title: () => t("已新建分组「{name}」", { name }), sub: skipped ? () => clauses([t("放进 {n} 个文件", { n: r.added.length }), t("跳过 {n} 个不能放的", { n: skipped })]) : () => t("放进 {n} 个文件", { n: r.added.length }) });
      return true;
    } catch (err) {
      const e = toCommandError(err);
      edit.value = { gid: "new", value: name, files: [...files], skipped: skippedBefore, err: e.message };
      return null;
    }
  }

  // ---- 放进 / 移出 ----
  /** 放进分组。`name` 为 null 时移出分组。返回实际放进的文件。 */
  async function moveTo(name: string | null, files: string[]): Promise<string[]> {
    const p = path.value;
    if (!p || !files.length) return [];
    try {
      if (name === null) {
        const r = await changelistRemove(p, [...files]);
        await after();
        flashPaths(r.removed);
        pod.result({ wcPath: p, tone: "ok", title: () => t("已移出分组"), sub: () => t("{n} 个文件", { n: r.removed.length }) });
        return r.removed;
      }
      const r = await changelistAdd(p, name, [...files]);
      await after();
      flashPaths(r.added);
      const why = r.skipped.map((s: ChangelistSkipped) => s.reason);
      if (!r.added.length) {
        pod.result({ wcPath: p, tone: "warn", persistent: false, ttl: 5000, title: () => t("没有文件放进分组"), sub: () => t("{what}不能放进分组：{why}", { what: skipText(why), why: whyLine(why) }) });
      } else if (why.length) {
        pod.result({ wcPath: p, tone: "warn", persistent: false, ttl: 5000, title: () => t("已放进「{name}」", { name: r.name }), sub: () => t("{n} 个文件，跳过 {what}：{why}", { n: r.added.length, what: skipText(why), why: whyLine(why) }) });
      } else {
        pod.result({ wcPath: p, tone: "ok", title: () => t("已放进「{name}」", { name: r.name }), sub: () => t("{n} 个文件", { n: r.added.length }) });
      }
      return r.added;
    } catch (err) {
      pod.result({ wcPath: p, tone: "err", persistent: true, title: name === null ? () => t("没能移出分组") : () => t("没能放进分组"), sub: toCommandError(err).message });
      return [];
    }
  }

  // ---- 删除（只给撤销，不弹确认） ----
  async function deleteGroup(name: string) {
    const p = path.value;
    const files = filesOf(name).map((s) => s.path);
    try {
      await changelistDelete(p, name);
    } catch (err) {
      pod.result({ wcPath: p, tone: "err", persistent: true, title: () => t("没能删除分组"), sub: toCommandError(err).message });
      return;
    }
    const was = order.value[p] ?? names.value;
    await after();
    flashPaths(files);
    pod.undo({
      wcPath: p,
      title: () => t("已删除分组「{name}」", { name }),
      sub: files.length ? () => t("{n} 个文件回到未分组", { n: files.length }) : undefined,
      onUndo: () => void undoDelete(p, name, files, was),
    });
  }
  async function undoDelete(p: string, name: string, files: string[], was: string[]) {
    try {
      if (files.length) await changelistAdd(p, name, [...files]);
      else await changelistCreate(p, name);
    } catch (err) {
      pod.result({ wcPath: p, tone: "err", persistent: true, title: () => t("没能恢复分组"), sub: toCommandError(err).message });
      return;
    }
    order.value = { ...order.value, [p]: was };
    await after();
    flashPaths(files);
    pod.result({ wcPath: p, tone: "ok", title: () => t("已恢复分组「{name}」", { name }) });
  }

  return {
    view,
    names,
    items,
    edit,
    flash,
    flashOut,
    localOnly,
    filesOf,
    groupOf,
    whyNot,
    isFolded,
    toggleFold,
    flashPaths,
    load,
    nameError,
    startNew,
    startRename,
    cancelEdit,
    commitEdit,
    createWith,
    moveTo,
    deleteGroup,
  };
});
