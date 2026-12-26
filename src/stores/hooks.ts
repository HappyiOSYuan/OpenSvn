import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type {
  HookCheck,
  HookContent,
  HookEntry,
  HookFilePreview,
  HookCfgs,
  HookFiles,
  HookForm,
  HookForms,
  HookName,
  HookRulesConfig,
  PreCommitCfg,
} from "../api/types";
import { usePodStore } from "./pod";
import { plain, useServerStore } from "./server";
import { t } from "../i18n";
import { clauses, listText } from "../i18n";
import { ALL_HOOKS, hideUrl, hookTitle, isHook, periodProblem } from "../utils/hookForm";

export interface HookEditor {
  name: string;
  loading: boolean;
  /** Reading failed. */
  error: string;
  data: HookContent | null;
  content: string;
  /** What the server has; null for a file that does not exist yet. */
  saved: string | null;
  sha: string | null;
  check: HookCheck | null;
  preview: HookFilePreview | null;
  mode: "code" | "diff";
  /** The line to scroll to; `n` changes on every request. */
  jump: { line: number; n: number } | null;
}

export type HookDialog =
  | { kind: "new"; hook?: string }
  | { kind: "backups" }
  | { kind: "savediff"; preview: HookFilePreview }
  | { kind: "conflict" }
  | { kind: "overwrite"; modified: string[]; run: () => void }
  | { kind: "convert" }
  | { kind: "sample"; hook: string; run: () => void }
  | { kind: "rulesRemove" }
  | { kind: "restore"; hook: HookName; modified: string[] }
  | { kind: "log"; hook: HookName };

/** The samples that fail as they are; `post-*` ones only warn. */
const FAILING_SAMPLES = ["start-commit", "pre-commit", "post-commit", "post-revprop-change", "post-lock", "post-unlock"];

/** The nine hooks as [name, what it is] pairs; the second follows the language. */
export const STANDARD_HOOKS: [string, string][] = ALL_HOOKS.map(
  (h) => Object.defineProperty([h.name as string, ""], 1, { get: () => h.title, enumerable: true }) as [string, string],
);

/** What the form of a hook edits: the server's config, without the merge check (it has its own buttons). */
function draftOf(f: HookForm): any {
  const cfg = plain(f.config ?? f.defaults) as any;
  if (f.hook === "pre-commit") delete cfg.guard;
  return cfg;
}
const anyRule = (c: HookRulesConfig) => c.require_message.enabled || c.ticket.enabled || c.max_file_size.enabled || c.forbidden_extensions.enabled;

export const useHooksStore = defineStore("hooks", () => {
  const sv = useServerStore();
  const pod = usePodStore();

  const files = ref<HookFiles | null>(null);
  const filesError = ref("");
  const forms = ref<HookForms | null>(null);
  const formsError = ref("");
  /** What each form shows, and what the server has (as JSON). */
  const drafts = ref<Record<string, any>>({});
  const bases = ref<Record<string, string>>({});
  /** A hook not created yet, switched on but not applied. */
  const draftOn = ref<HookName | "">("");
  /** Why the last apply of a hook failed. */
  const failed = ref<Record<string, string>>({});
  /** The directory rule open in the editor. */
  const rule = ref("");
  /** The trial pane covers the right side. */
  const sim = ref(false);
  /** A script to open once that repository's hooks are read (set from outside the page). */
  let wanted: { repo: string; file: string } | null = null;
  /** The standard hook or file name shown on the right; "" is the overview. */
  const sel = ref("");
  /** A standard hook: show its script instead of the settings. */
  const script = ref(false);
  const ed = ref<HookEditor | null>(null);
  const dlg = ref<HookDialog | null>(null);
  /** Unsaved work and somewhere the user wants to go. */
  /** `closing`: the question came from the window refusing to close. */
  const ask = ref<{ go: () => void; closing?: boolean; to?: string } | null>(null);
  const busy = ref<"" | "save" | "form" | "toggle" | "sample">("");
  /** The file list on the left is shown (remembered). */
  const rail = ref(localStorage.getItem("opensvn.hooks.rail") !== "0");
  watch(rail, (v) => localStorage.setItem("opensvn.hooks.rail", v ? "1" : "0"));
  let key = "";
  let jumps = 0;
  /** The line to go to once that script is read. */
  let jumpAfter: { name: string; line: number } | null = null;

  const repo = () => sv.curRepo ?? "";
  const nid = () => sv.nodeId;
  const stale = (k: string) => k !== key;

  const editorDirty = computed(() => !!ed.value && !!ed.value.data?.editable && ed.value.content !== ed.value.saved);
  const formOf = (hook: string): HookForm | undefined => forms.value?.hooks.find((f) => f.hook === hook);
  const formDirty = (hook: string) => !!drafts.value[hook] && JSON.stringify(drafts.value[hook]) !== bases.value[hook];
  /** The hook whose form has work that is not on the server (switching a new one on counts). */
  const dirtyHook = computed<HookName | "">(() => ALL_HOOKS.find((h) => formDirty(h.name))?.name ?? draftOn.value);
  const dirty = computed(() => editorDirty.value || !!dirtyHook.value);
  const isWindows = computed(() => files.value?.platform === "windows");
  const entry = (name: string): HookEntry | undefined => files.value?.files.find((f) => f.name === name);
  /** The files of a standard hook: the live one (if any) and the switched off one. */
  function slot(hook: string) {
    const list = files.value?.files ?? [];
    const live = list.find((f) => f.kind === "standard" && f.hook === hook && f.exists);
    const off = list.find((f) => f.disabled && f.hook === hook);
    return { live, off, enabled: !!live, exists: !!(live || off) };
  }
  const fileNameOf = (hook: string) => (isWindows.value ? `${hook}.bat` : hook);

  const rulesScript = computed(() => (isWindows.value ? "opensvn-commit-rules.ps1" : "opensvn-commit-rules.sh"));
  /** The rules script or a setting was edited by hand and cannot be read: the pre-commit form stands back. */
  const converted = computed(() => {
    const f = formOf("pre-commit");
    return f?.state === "manual" || !!f?.modified.includes(rulesScript.value);
  });

  // ---------- loading ----------
  function reset() {
    files.value = null;
    filesError.value = "";
    forms.value = null;
    formsError.value = "";
    drafts.value = {};
    bases.value = {};
    draftOn.value = "";
    failed.value = {};
    rule.value = "";
    sim.value = false;
    sel.value = "";
    script.value = false;
    ed.value = null;
    dlg.value = null;
    ask.value = null;
    busy.value = "";
  }
  async function load() {
    if (!sv.curRepo) return;
    const k = `${nid()}\n${repo()}`;
    if (k !== key) {
      key = k;
      reset();
    }
    await refresh();
    takeWanted();
  }
  function takeWanted() {
    const w = wanted;
    if (!w || w.repo !== repo() || !files.value) return;
    wanted = null;
    select(w.file, true);
  }
  /** Open `file` in the editor when that repository's hooks page shows (at once when it already does). */
  function want(w: { repo: string; file: string }) {
    wanted = w;
    if (key === `${nid()}\n${repo()}` && nid() === "local") takeWanted();
  }
  async function loadFiles() {
    const k = key;
    try {
      const list = await api.hookFiles(nid(), repo());
      if (stale(k)) return;
      files.value = list;
      filesError.value = "";
    } catch (e) {
      if (!stale(k)) filesError.value = sv.noteErr(e);
    }
  }
  /** Forms with unsaved work keep it; the others show what the server has. */
  function takeForms(next: HookForms) {
    for (const f of next.hooks) {
      const server = draftOf(f);
      if (!formDirty(f.hook)) drafts.value[f.hook] = server;
      bases.value[f.hook] = JSON.stringify(server);
    }
    if (draftOn.value && next.hooks.find((f) => f.hook === draftOn.value)?.state !== "none") draftOn.value = "";
    forms.value = next;
  }
  async function loadForms() {
    const k = key;
    try {
      const next = await api.hookFormsGet(nid(), repo());
      if (!stale(k)) (takeForms(next), (formsError.value = ""));
    } catch (e) {
      if (!stale(k)) formsError.value = sv.noteErr(e);
    }
  }
  const refresh = () => Promise.all([loadFiles(), loadForms()]);

  // ---------- selection and editor ----------
  /** The file a selection edits; null: the hook does not exist. */
  function editorName(name: string): string | null {
    if (!isHook(name)) return name;
    const s = slot(name);
    return s.live?.name ?? s.off?.name ?? null;
  }
  const isEditorView = (name: string, asScript: boolean) => asScript || (name !== "" && !isHook(name));

  async function show(name: string, asScript = false) {
    if (name !== sel.value) rule.value = "";
    sim.value = false;
    sel.value = name;
    script.value = asScript;
    const file = isEditorView(name, asScript) ? editorName(name) : null;
    if (!file) return void (ed.value = null);
    await openFile(file);
  }
  /** What "you are about to …" says in the unsaved question. */
  const goingTo = (name: string, asScript: boolean) =>
    !name ? t("切换到总览") : asScript ? t("打开 {name} 的脚本", { name }) : isHook(name) ? t("切换到「{title}（{hook}）」", { title: hookTitle(name), hook: name }) : t("打开 {name}", { name });
  /** Go to a hook, the overview or a file; asks first when something is unsaved. */
  function select(name: string, asScript = false) {
    // Choosing the current hook again closes the rule editor.
    if (name === sel.value && asScript === script.value && !sim.value && !ed.value?.error) return void (rule.value = "");
    const leaving = editorDirty.value || (!!dirtyHook.value && (name !== dirtyHook.value || asScript));
    if (leaving) return void (ask.value = { go: () => void show(name, asScript), to: goingTo(name, asScript) });
    void show(name, asScript);
  }

  const blank = (name: string): HookEditor => ({ name, loading: true, error: "", data: null, content: "", saved: "", sha: null, check: null, preview: null, mode: "code", jump: null });

  async function openFile(name: string) {
    const k = key;
    ed.value = blank(name);
    const cur = ed.value;
    try {
      const data = await api.hookFileRead(nid(), repo(), name);
      if (stale(k) || ed.value !== cur) return;
      cur.data = data;
      cur.content = cur.saved = data.content ?? "";
      cur.sha = data.sha256;
      cur.loading = false;
      if (jumpAfter?.name === name) (jumpTo(jumpAfter.line), (jumpAfter = null));
      if (data.editable && data.content !== null) void runCheck();
    } catch (e) {
      if (stale(k) || ed.value !== cur) return;
      cur.loading = false;
      cur.error = sv.noteErr(e);
    }
  }
  /** A new file: nothing is written until it is saved. */
  function newFile(name: string, content: string) {
    const go = () => {
      const standard = STANDARD_HOOKS.find(([h]) => h === name || fileNameOf(h) === name)?.[0];
      sim.value = false;
      sel.value = standard ?? name;
      script.value = true;
      ed.value = {
        ...blank(name),
        loading: false,
        data: { name, exists: false, content: "", sha256: null, size: 0, editable: true, reason: null, newline: "lf", bom: false },
        content,
        saved: null,
      };
      void runCheck();
    };
    if (dirty.value) ask.value = { go };
    else go();
  }
  /** A new hook starts with a script that lets the work through. */
  async function createHook(hook: string, name = fileNameOf(hook)) {
    let content: string;
    try {
      content = await api.hookDefaultScript(nid(), hook);
    } catch (e) {
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: () => t("没能创建 {name}", { name }), sub: sv.noteErr(e) });
      return;
    }
    dlg.value = null;
    newFile(name, isWindows.value ? content.replace(/\r?\n/g, "\r\n") : content);
  }

  let checkTimer = 0;
  function setContent(v: string) {
    const e = ed.value;
    if (!e) return;
    e.content = v;
    window.clearTimeout(checkTimer);
    checkTimer = window.setTimeout(() => void runCheck(), 400);
  }
  async function runCheck() {
    const e = ed.value;
    if (!e) return;
    const content = e.content;
    try {
      const check = await api.hookFileCheck(nid(), repo(), e.name, content);
      if (ed.value === e && e.content === content) e.check = check;
    } catch (err) {
      if (ed.value === e) e.check = { checkable: false, ok: true, reason: toCommandError(err).message, errors: [], warnings: [] };
    }
  }
  function jumpTo(line: number) {
    if (!ed.value) return;
    ed.value.mode = "code";
    ed.value.jump = { line, n: ++jumps };
  }
  function stopAtError(check: HookCheck) {
    if (!ed.value) return;
    ed.value.check = check;
    const line = check.errors.find((e) => e.line)?.line;
    if (line) jumpTo(line);
  }
  async function showDiff(mode: "code" | "diff") {
    const e = ed.value;
    if (!e) return;
    e.mode = mode;
    if (mode !== "diff") return;
    e.preview = null;
    try {
      const p = await api.hookFilePreview(nid(), repo(), e.name, e.content);
      if (ed.value === e) e.preview = p;
    } catch (err) {
      if (ed.value === e) e.mode = "code";
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: () => t("没能算出差异"), sub: sv.noteErr(err) });
    }
  }
  /** `content` is the SVN sample of `hook`, line endings aside. */
  async function isSample(hook: string, content: string): Promise<boolean> {
    if (!entry(`${hook}.tmpl`)) return false;
    const sample = (await api.hookFileRead(nid(), repo(), `${hook}.tmpl`)).content;
    const plainText = (s: string) => s.replace(/\r\n/g, "\n");
    return sample !== null && plainText(sample) === plainText(content);
  }
  /** Check, then show what changes. */
  async function save() {
    const e = ed.value;
    if (!e || !editorDirty.value || busy.value) return;
    busy.value = "save";
    try {
      const p = await api.hookFilePreview(nid(), repo(), e.name, e.content);
      if (ed.value !== e) return;
      if (p.base_sha256 !== e.sha) dlg.value = { kind: "conflict" };
      else if (!p.check.ok) stopAtError(p.check);
      else {
        const review = () => (dlg.value = { kind: "savediff" as const, preview: p });
        const hook = e.saved === null ? STANDARD_HOOKS.find(([h]) => fileNameOf(h) === e.name)?.[0] : undefined;
        if (hook && FAILING_SAMPLES.includes(hook) && (await isSample(hook, e.content))) dlg.value = { kind: "sample", hook, run: review };
        else review();
      }
    } catch (err) {
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: () => t("没能保存 {name}", { name: e.name }), sub: sv.noteErr(err) });
    } finally {
      busy.value = "";
    }
  }
  /** Write the editor's text; false when nothing was written. */
  async function write(): Promise<boolean> {
    const e = ed.value;
    if (!e) return false;
    const content = e.content;
    busy.value = "save";
    try {
      const r = await api.hookFileSave(nid(), repo(), e.name, content, e.sha);
      if (!r.saved) {
        dlg.value = null;
        stopAtError(r.check);
        return false;
      }
      dlg.value = null;
      e.saved = content;
      e.sha = r.sha256;
      e.check = r.check;
      e.mode = "code";
      if (e.data) e.data.exists = true;
      pod.result({
        id: "srv-hook-file",
        wcPath: null,
        title: () => t("已保存 {name}", { name: e.name }),
        sub: r.backup || !r.check.checkable ? () => clauses([r.backup ? t("原内容备份为 {backup}", { backup: r.backup }) : "", r.check.checkable ? "" : t("没有做语法检查")].filter(Boolean)) : undefined,
        ttl: 5000,
      });
      void refresh();
      return true;
    } catch (err) {
      const ce = toCommandError(err);
      if (ce.kind === "authz_changed") dlg.value = { kind: "conflict" };
      else {
        dlg.value = null;
        pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: () => t("没能保存 {name}", { name: e.name }), sub: sv.noteErr(err) });
      }
      return false;
    } finally {
      busy.value = "";
    }
  }
  function reloadFile() {
    dlg.value = null;
    if (ed.value) void openFile(ed.value.name);
  }
  /** The other person's version is backed up by the save itself. */
  async function overwrite() {
    const e = ed.value;
    if (!e) return;
    try {
      e.sha = (await api.hookFileRead(nid(), repo(), e.name)).sha256;
    } catch (err) {
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: () => t("没能读取 {name}", { name: e.name }), sub: sv.noteErr(err) });
      return;
    }
    await write();
  }
  async function restore(id: string) {
    const e = ed.value;
    if (!e) return;
    try {
      await api.hookFileRestore(nid(), repo(), e.name, id);
      dlg.value = null;
      pod.result({ id: "srv-hook-file", wcPath: null, title: () => t("已回滚 {name}", { name: e.name }), sub: () => t("恢复为 {id}", { id }), ttl: 5000 });
      await refresh();
      await openFile(e.name);
    } catch (err) {
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: () => t("没能回滚"), sub: sv.noteErr(err) });
    }
  }

  async function toggle(hook: string) {
    if (busy.value) return;
    const state = formOf(hook)?.state;
    if (state === "none" && isHook(hook)) return toggleNew(hook);
    const s = slot(hook);
    if (!s.exists) return;
    const run = async () => {
      const k = key;
      busy.value = "toggle";
      try {
        const list = s.enabled ? await api.hookDisable(nid(), repo(), hook) : await api.hookEnable(nid(), repo(), hook);
        if (stale(k)) return;
        files.value = list;
        pod.result({
          id: "srv-hook-switch",
          wcPath: null,
          title: s.enabled ? () => t("已停用 {hook}", { hook }) : () => t("已启用 {hook}", { hook }),
          sub: !s.enabled ? undefined : hook === "pre-commit" ? () => t("现在所有提交都会直接放行") : hook === "pre-revprop-change" ? () => t("现在任何人都不能修改历史提交说明") : undefined,
          ttl: 5000,
        });
        await Promise.all([refresh(), sv.loadHook()]);
        if (!stale(k) && sel.value === hook && ed.value) await show(hook, script.value);
      } catch (e) {
        if (!stale(k)) pod.result({ id: "srv-hook-switch", wcPath: null, tone: "err", title: s.enabled ? () => t("没能停用 {hook}", { hook }) : () => t("没能启用 {hook}", { hook }), sub: sv.noteErr(e) });
      } finally {
        if (!stale(k)) busy.value = "";
      }
    };
    // The file is renamed: unsaved text in it has to be dealt with first.
    const proceed = () => {
      if (sel.value === hook && editorDirty.value) ask.value = { go: () => void run() };
      else void run();
    };
    if (!s.enabled && s.off?.sample && FAILING_SAMPLES.includes(hook)) dlg.value = { kind: "sample", hook, run: proceed };
    else proceed();
  }
  /** A hook not created yet: the switch only opens a draft, Apply writes it. */
  function toggleNew(hook: HookName) {
    if (draftOn.value === hook) {
      draftOn.value = "";
      drafts.value[hook] = JSON.parse(bases.value[hook]);
      delete failed.value[hook];
      return;
    }
    const go = () => {
      draftOn.value = hook;
      void show(hook);
    };
    if (editorDirty.value || (dirtyHook.value && dirtyHook.value !== hook)) ask.value = { go, to: goingTo(hook, false) };
    else go();
  }
  /** Open a hook's form with something filled in (the starting points of an empty repository). */
  function start(hook: HookName, fill: (draft: any) => void) {
    const go = () => {
      void show(hook);
      fill(drafts.value[hook]);
      if (formOf(hook)?.state === "none") draftOn.value = hook;
    };
    if (editorDirty.value || (dirtyHook.value && dirtyHook.value !== hook)) ask.value = { go, to: goingTo(hook, false) };
    else go();
  }
  /** Open the broken script and stop at the line. */
  function fix(hook: HookName) {
    const err = formOf(hook)?.error;
    const file = err?.file.split(/[/\\]/).pop();
    const target = file && file !== fileNameOf(hook) && entry(file)?.exists ? file : hook;
    const name = editorName(target);
    jumpAfter = err?.line && name ? { name, line: err.line } : null;
    select(target, true);
    if (jumpAfter && ed.value?.name === jumpAfter.name && !ed.value.loading) (jumpTo(jumpAfter.line), (jumpAfter = null));
  }

  // ---------- hooks still the SVN sample ----------
  /** The ones svn (or OpenSvn's pre-commit / post-commit) runs: they refuse or warn until replaced. */
  const samples = computed(() => {
    const list = files.value?.files ?? [];
    return list.filter((f) => {
      if (!f.sample || !f.enabled || f.disabled) return false;
      const front = f.hook?.endsWith(".local") ? f.hook.slice(0, -".local".length) : null;
      return !front || list.some((x) => x.kind === "standard" && x.hook === front && x.exists && x.opensvn);
    });
  });
  /** Unsaved text in one of `names` is dealt with before the file changes underneath it. */
  function thenReload(names: string[], change: () => Promise<void>) {
    const go = async () => {
      await change();
      await refresh();
      const open = ed.value?.name;
      if (open && names.includes(open) && entry(open)?.exists) await openFile(open);
    };
    if (editorDirty.value && ed.value && names.includes(ed.value.name)) ask.value = { go: () => void go() };
    else void go();
  }
  function useDefaults() {
    if (busy.value) return;
    thenReload(samples.value.map((f) => f.name), async () => {
      busy.value = "sample";
      try {
        const r = await api.hookUseDefaults(nid(), repo());
        files.value = r.files;
        if (r.failed.length)
          pod.result({ id: "srv-hook-sample", wcPath: null, tone: "err", persistent: true, title: () => t("{names} 没能换成能用的脚本", { names: listText(r.failed.map((x) => x.name)) }), sub: r.failed[0].error });
        else pod.result({ id: "srv-hook-sample", wcPath: null, title: () => t("已换成能用的脚本"), sub: () => t("{names}，原文件已备份", { names: listText(r.replaced) }), ttl: 6000 });
        await sv.loadHook();
      } catch (e) {
        pod.result({ id: "srv-hook-sample", wcPath: null, tone: "err", persistent: true, title: () => t("没能换成能用的脚本"), sub: sv.noteErr(e) });
      } finally {
        busy.value = "";
      }
    });
  }
  function disableSample(name: string) {
    if (busy.value) return;
    thenReload([name], async () => {
      busy.value = "toggle";
      try {
        files.value = await api.hookDisable(nid(), repo(), name);
        pod.result({ id: "srv-hook-switch", wcPath: null, title: () => t("已停用 {hook}", { hook: name }), ttl: 5000 });
        await sv.loadHook();
      } catch (e) {
        pod.result({ id: "srv-hook-switch", wcPath: null, tone: "err", title: () => t("没能停用 {hook}", { hook: name }), sub: sv.noteErr(e) });
      } finally {
        busy.value = "";
      }
    });
  }

  // ---------- hook forms ----------
  /** Why the draft cannot be applied; "" when it can. */
  function problem(hook: HookName): string {
    const d = drafts.value[hook];
    if (!d) return "";
    const lists: { periods: any[] }[] = hook === "start-commit" ? [d] : hook === "pre-commit" ? d.dirs : [];
    for (const item of lists) {
      for (const p of item.periods) {
        const why = periodProblem(p);
        if (why) return why;
      }
    }
    if (hook === "pre-commit") {
      for (const r of d.dirs as PreCommitCfg["dirs"]) {
        if (!r.name.trim()) return t("有目录规则还没有名称");
        if (!r.path.trim().startsWith("/")) return t("规则「{name}」的目录要以 / 开头", { name: r.name });
      }
    }
    if (d.notify?.enabled && !/^https?:\/\/\S+$/i.test(d.notify.url.trim())) return t("群机器人地址要以 http:// 或 https:// 开头");
    if (d.message_enabled && !d.message.trim()) return t("提示文字还是空的");
    return "";
  }
  /**
   * The merge check as the server has it: the form writes it back unchanged. A switched-off
   * pre-commit is "not installed" but keeps its lists; when the two sources differ the one that
   * has lists wins, so that a save never drops the check.
   */
  const guard = () => {
    const s = sv.hook;
    const read = s && (s.installed || s.disabled) ? s.config : null;
    return read ?? (formOf("pre-commit")?.config as PreCommitCfg | null)?.guard ?? null;
  };
  /** Everything that is switched off and empty: applying it means uninstalling the rules. */
  function emptied(hook: HookName, cfg: any): boolean {
    if (hook !== "pre-commit" || cfg.guard || cfg.dirs.length || anyRule(cfg.rules)) return false;
    const had = formOf(hook)?.config as PreCommitCfg | null | undefined;
    return !!had && (anyRule(had.rules) || had.dirs.length > 0);
  }

  /** Write one hook's form to the server; false when nothing was written. */
  async function apply(hook: HookName, confirm = false): Promise<boolean> {
    const form = formOf(hook);
    const draft = drafts.value[hook];
    if (!form || !draft || busy.value) return false;
    const why = problem(hook);
    if (why) {
      failed.value[hook] = why;
      return false;
    }
    const cfg = plain(draft) as any;
    if (hook === "pre-commit") cfg.guard = plain(guard());
    if (emptied(hook, cfg)) {
      dlg.value = { kind: "rulesRemove" };
      return false;
    }
    return send(hook, () => api.hookFormSave(nid(), repo(), hook, cfg as HookCfgs[HookName], confirm), () => void apply(hook, true), confirm);
  }
  /** Takes OpenSvn's rules out; the repository's own script goes back. */
  const removeRules = (confirm = false): Promise<boolean> =>
    send("pre-commit", () => api.hookFormRemove(nid(), repo(), "pre-commit", confirm), () => void removeRules(true), confirm, true);

  async function send(hook: HookName, call: () => ReturnType<typeof api.hookFormRemove>, again: () => void, confirmed: boolean, removing = false): Promise<boolean> {
    const k = key;
    busy.value = "form";
    delete failed.value[hook];
    try {
      const r = await call();
      if (stale(k)) return false;
      if (r.needs_confirm) {
        dlg.value = { kind: "overwrite", modified: r.modified, run: () => ((dlg.value = null), again()) };
        return false;
      }
      dlg.value = null;
      // What was sent is on the server now: the form follows what the server answers.
      bases.value[hook] = JSON.stringify(drafts.value[hook]);
      if (draftOn.value === hook) draftOn.value = "";
      takeForms(r.forms);
      pod.result({
        id: "srv-hook-form",
        wcPath: null,
        title: removing ? () => t("提交拦截规则已卸载") : () => t("已应用改动"),
        sub: removing ? undefined : confirmed && r.modified.length ? () => t("{hook} 已写到服务器，手改过的文件已先备份", { hook }) : () => t("{hook} 已写到服务器", { hook }),
        ttl: 4000,
      });
      await Promise.all([loadFiles(), sv.loadHook()]);
      return true;
    } catch (e) {
      if (!stale(k)) {
        failed.value[hook] = hideUrl(sv.noteErr(e), drafts.value[hook]?.notify?.url ?? "");
        dlg.value = null;
      }
      return false;
    } finally {
      if (!stale(k)) busy.value = "";
    }
  }
  /** Writes what the server already has once more: repairs permissions. */
  async function resave(hook: HookName) {
    const cfg = formOf(hook)?.config;
    if (!cfg || busy.value) return;
    await send(hook, () => api.hookFormSave(nid(), repo(), hook, plain(cfg), false), () => void apply(hook, true), false);
  }
  /** Make sure the rules script is there, then open it for editing. */
  async function convert() {
    dlg.value = null;
    if ((formDirty("pre-commit") || !formOf("pre-commit")?.config) && !(await apply("pre-commit"))) return;
    select(rulesScript.value, true);
  }
  /** Back to the forms: asks first. */
  function restoreForm(hook: HookName) {
    const f = formOf(hook);
    if (f && !busy.value) dlg.value = { kind: "restore", hook, modified: f.modified };
  }
  /** The backend backs the edited files up. */
  async function doRestore(hook: HookName) {
    const f = formOf(hook);
    if (!f || busy.value) return;
    const cfg = plain(f.config ?? f.defaults) as any;
    if (hook === "pre-commit") cfg.guard = plain(guard());
    await send(hook, () => api.hookFormSave(nid(), repo(), hook, cfg, true), () => {}, true);
  }

  // ---------- unsaved work ----------
  function discard() {
    const e = ed.value;
    if (e && editorDirty.value) {
      if (e.saved === null) ed.value = null;
      else {
        e.content = e.saved;
        e.mode = "code";
        void runCheck();
      }
    }
    for (const h of ALL_HOOKS) {
      if (!formDirty(h.name)) continue;
      drafts.value[h.name] = JSON.parse(bases.value[h.name]);
      delete failed.value[h.name];
    }
    draftOn.value = "";
    rule.value = "";
  }
  /** The main process waits to hear whether the close (or quit) it asked for goes on. */
  const stayOpen = (a: { closing?: boolean } | null) => a?.closing && window.opensvn?.closeAnswer?.(false);
  function answer(how: "stay" | "discard" | "save") {
    const a = ask.value;
    if (!a) return;
    ask.value = null;
    if (how === "stay") return void stayOpen(a);
    if (how === "discard") {
      discard();
      a.go();
      return;
    }
    void (async () => {
      const saved = (!editorDirty.value || (await write())) && (!dirtyHook.value || (await apply(dirtyHook.value)));
      if (saved) a.go();
      else stayOpen(a);
    })();
  }
  /** True: go ahead. Otherwise the user is asked and `go` runs if they let it. */
  function mayLeave(go: () => void): boolean {
    if (!dirty.value) return true;
    stayOpen(ask.value);
    ask.value = { go };
    return false;
  }
  sv.guardTab(mayLeave);

  let closing = false;
  // The close may still be refused by another question (running tasks): new edits are asked about again.
  watch(dirty, (d) => {
    if (d) closing = false;
  });
  window.addEventListener("beforeunload", (ev) => {
    if (closing || !dirty.value) return;
    ev.preventDefault();
    ev.returnValue = false;
    ask.value = {
      closing: true,
      go: () => {
        closing = true;
        // In the app the main process carries on with what was asked for: close, quit or reload.
        if (window.opensvn?.closeAnswer) window.opensvn.closeAnswer(true);
        else window.close();
      },
    };
  });

  // Uninstalling the merge check is meant: the forms' copy of its lists must not bring it back.
  watch(
    () => sv.guardRemoved,
    () => {
      const cfg = formOf("pre-commit")?.config as PreCommitCfg | null | undefined;
      if (cfg) cfg.guard = null;
    },
    { flush: "sync" },
  );

  // The merge check writes into hooks/ too.
  watch(
    () => sv.hook,
    (h) => {
      if (h && key === `${nid()}\n${repo()}`) void refresh();
    },
  );

  return {
    rail, files, filesError, forms, formsError, drafts, draftOn, failed, rule, sim, sel, script, ed, dlg, ask, busy,
    editorDirty, dirtyHook, dirty, isWindows, rulesScript, converted,
    formOf, formDirty, entry, slot, fileNameOf, editorName,
    load, refresh, want, select, show, openFile, newFile, createHook, samples, useDefaults, disableSample, setContent, runCheck, jumpTo, showDiff, save, write, reloadFile, overwrite, restore, toggle,
    toggleNew, start, fix, problem, apply, resave, removeRules, convert, restoreForm, doRestore, discard, answer, mayLeave,
  };
});
