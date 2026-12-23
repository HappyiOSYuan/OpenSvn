import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type {
  HookCheck,
  HookContent,
  HookEntry,
  HookFilePreview,
  HookFiles,
  HookMessageStatus,
  HookRulesConfig,
  HookRulesStatus,
} from "../api/types";
import { usePodStore } from "./pod";
import { plain, useServerStore } from "./server";
import { t } from "../i18n";
import { clauses, listText } from "../i18n";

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
  | { kind: "rulesRemove" };

/** The samples that fail as they are; `post-*` ones only warn. */
const FAILING_SAMPLES = ["start-commit", "pre-commit", "post-commit", "post-revprop-change", "post-lock", "post-unlock"];

/** A [hook, when it runs] pair whose text follows the language. */
const stdHook = (name: string, when: () => string) => Object.defineProperty([name, ""], 1, { get: when, enumerable: true }) as [string, string];
export const STANDARD_HOOKS: [string, string][] = [
  stdHook("start-commit", () => t("准备提交前（未传文件）")),
  stdHook("pre-commit", () => t("提交写入前（可拦截）")),
  stdHook("post-commit", () => t("提交完成后（通知与提示）")),
  stdHook("pre-revprop-change", () => t("修改版本属性前（如提交说明）")),
  stdHook("post-revprop-change", () => t("修改版本属性后")),
  stdHook("pre-lock", () => t("锁定文件前")),
  stdHook("post-lock", () => t("锁定文件后")),
  stdHook("pre-unlock", () => t("解锁文件前")),
  stdHook("post-unlock", () => t("解锁文件后")),
];

export const useHooksStore = defineStore("hooks", () => {
  const sv = useServerStore();
  const pod = usePodStore();

  const files = ref<HookFiles | null>(null);
  const filesError = ref("");
  const rules = ref<HookRulesStatus | null>(null);
  const rulesForm = ref<HookRulesConfig | null>(null);
  const rulesBase = ref("");
  const rulesError = ref("");
  const msg = ref<HookMessageStatus | null>(null);
  const msgForm = ref({ enabled: false, message: "" });
  const msgBase = ref("");
  const msgError = ref("");
  /** A script to open once that repository's hooks are read (set from outside the page). */
  let wanted: { repo: string; file: string } | null = null;
  /** The standard hook or file name shown on the right. */
  const sel = ref("pre-commit");
  /** pre-commit / post-commit: show the entry script instead of the settings. */
  const script = ref(false);
  const ed = ref<HookEditor | null>(null);
  const dlg = ref<HookDialog | null>(null);
  /** Unsaved work and somewhere the user wants to go. */
  /** `closing`: the question came from the window refusing to close. */
  const ask = ref<{ go: () => void; closing?: boolean } | null>(null);
  const busy = ref<"" | "save" | "rules" | "msg" | "toggle" | "sample">("");
  /** The file list on the left is shown (remembered). */
  const rail = ref(localStorage.getItem("opensvn.hooks.rail") !== "0");
  watch(rail, (v) => localStorage.setItem("opensvn.hooks.rail", v ? "1" : "0"));
  let key = "";
  let jumps = 0;

  const repo = () => sv.curRepo ?? "";
  const nid = () => sv.nodeId;
  const stale = (k: string) => k !== key;

  const editorDirty = computed(() => !!ed.value && !!ed.value.data?.editable && ed.value.content !== ed.value.saved);
  const rulesDirty = computed(() => !!rulesForm.value && JSON.stringify(rulesForm.value) !== rulesBase.value);
  const msgDirty = computed(() => !!msgBase.value && JSON.stringify(msgForm.value) !== msgBase.value);
  const dirty = computed(() => editorDirty.value || rulesDirty.value || msgDirty.value);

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
  /** The rules script was edited by hand: the forms stand back (the backend says so, nothing is stored here). */
  const converted = computed(() => !!rules.value?.modified.includes(rulesScript.value));

  // ---------- loading ----------
  function reset() {
    files.value = null;
    filesError.value = "";
    rules.value = null;
    rulesForm.value = null;
    rulesBase.value = "";
    rulesError.value = "";
    msg.value = null;
    msgForm.value = { enabled: false, message: "" };
    msgBase.value = "";
    msgError.value = "";
    sel.value = "pre-commit";
    script.value = false;
    ed.value = null;
    dlg.value = null;
    ask.value = null;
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
  function takeRules(st: HookRulesStatus) {
    const keep = rulesDirty.value;
    rules.value = st;
    if (keep) return;
    rulesForm.value = plain(st.config ?? st.defaults);
    rulesBase.value = JSON.stringify(rulesForm.value);
  }
  function takeMsg(st: HookMessageStatus) {
    const keep = msgDirty.value;
    msg.value = st;
    if (keep) return;
    msgForm.value = { enabled: st.installed, message: (st.config ?? st.defaults).message };
    msgBase.value = JSON.stringify(msgForm.value);
  }
  async function loadRules() {
    const k = key;
    try {
      const st = await api.hookRulesGet(nid(), repo());
      if (!stale(k)) (takeRules(st), (rulesError.value = ""));
    } catch (e) {
      if (!stale(k)) rulesError.value = sv.noteErr(e);
    }
  }
  async function loadMsg() {
    const k = key;
    try {
      const st = await api.hookMessageGet(nid(), repo());
      if (!stale(k)) (takeMsg(st), (msgError.value = ""));
    } catch (e) {
      if (!stale(k)) msgError.value = sv.noteErr(e);
    }
  }
  const refresh = () => Promise.all([loadFiles(), loadRules(), loadMsg()]);

  // ---------- selection and editor ----------
  /** The file a selection edits; null: the hook does not exist. */
  function editorName(name: string): string | null {
    if (!STANDARD_HOOKS.some(([h]) => h === name)) return name;
    const s = slot(name);
    return s.live?.name ?? s.off?.name ?? null;
  }
  const isEditorView = (name: string, asScript: boolean) => asScript || (name !== "pre-commit" && name !== "post-commit");

  async function show(name: string, asScript = false) {
    sel.value = name;
    script.value = asScript;
    const file = isEditorView(name, asScript) ? editorName(name) : null;
    if (!file) return void (ed.value = null);
    await openFile(file);
  }
  /** Go to a hook or a file; asks first when the editor has unsaved text. */
  function select(name: string, asScript = false) {
    if (name === sel.value && asScript === script.value && ed.value && !ed.value.error) return;
    if (editorDirty.value) return void (ask.value = { go: () => void show(name, asScript) });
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
    if (editorDirty.value) ask.value = { go };
    else go();
  }
  /** A new hook starts with a script that lets the work through. */
  async function createHook(hook: string, name = fileNameOf(hook)) {
    let content: string;
    try {
      content = await api.hookDefaultScript(nid(), hook);
    } catch (e) {
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: t("没能创建 {name}", { name }), sub: sv.noteErr(e) });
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
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: t("没能算出差异"), sub: sv.noteErr(err) });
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
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: t("没能保存 {name}", { name: e.name }), sub: sv.noteErr(err) });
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
        title: t("已保存 {name}", { name: e.name }),
        sub: clauses([r.backup ? t("原内容备份为 {backup}", { backup: r.backup }) : "", r.check.checkable ? "" : t("没有做语法检查")].filter(Boolean)) || undefined,
        ttl: 5000,
      });
      void refresh();
      return true;
    } catch (err) {
      const ce = toCommandError(err);
      if (ce.kind === "authz_changed") dlg.value = { kind: "conflict" };
      else {
        dlg.value = null;
        pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: t("没能保存 {name}", { name: e.name }), sub: sv.noteErr(err) });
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
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: t("没能读取 {name}", { name: e.name }), sub: sv.noteErr(err) });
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
      pod.result({ id: "srv-hook-file", wcPath: null, title: t("已回滚 {name}", { name: e.name }), sub: t("恢复为 {id}", { id }), ttl: 5000 });
      await refresh();
      await openFile(e.name);
    } catch (err) {
      pod.result({ id: "srv-hook-file", wcPath: null, tone: "err", title: t("没能回滚"), sub: sv.noteErr(err) });
    }
  }

  async function toggle(hook: string) {
    const s = slot(hook);
    if (!s.exists || busy.value) return;
    const run = async () => {
      busy.value = "toggle";
      try {
        files.value = s.enabled ? await api.hookDisable(nid(), repo(), hook) : await api.hookEnable(nid(), repo(), hook);
        pod.result({
          id: "srv-hook-switch",
          wcPath: null,
          title: s.enabled ? t("已停用 {hook}", { hook }) : t("已启用 {hook}", { hook }),
          sub: s.enabled && hook === "pre-commit" ? t("现在所有提交都会直接放行") : undefined,
          ttl: 5000,
        });
        await Promise.all([refresh(), sv.loadHook()]);
        if (sel.value === hook && ed.value) await show(hook, script.value);
      } catch (e) {
        pod.result({ id: "srv-hook-switch", wcPath: null, tone: "err", title: s.enabled ? t("没能停用 {hook}", { hook }) : t("没能启用 {hook}", { hook }), sub: sv.noteErr(e) });
      } finally {
        busy.value = "";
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
          pod.result({ id: "srv-hook-sample", wcPath: null, tone: "err", persistent: true, title: t("{names} 没能换成能用的脚本", { names: listText(r.failed.map((x) => x.name)) }), sub: r.failed[0].error });
        else pod.result({ id: "srv-hook-sample", wcPath: null, title: t("已换成能用的脚本"), sub: t("{names}，原文件已备份", { names: listText(r.replaced) }), ttl: 6000 });
        await sv.loadHook();
      } catch (e) {
        pod.result({ id: "srv-hook-sample", wcPath: null, tone: "err", persistent: true, title: t("没能换成能用的脚本"), sub: sv.noteErr(e) });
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
        pod.result({ id: "srv-hook-switch", wcPath: null, title: t("已停用 {hook}", { hook: name }), ttl: 5000 });
        await sv.loadHook();
      } catch (e) {
        pod.result({ id: "srv-hook-switch", wcPath: null, tone: "err", title: t("没能停用 {hook}", { hook: name }), sub: sv.noteErr(e) });
      } finally {
        busy.value = "";
      }
    });
  }

  // ---------- commit rules ----------
  const anyRule = (c: HookRulesConfig) => c.require_message.enabled || c.ticket.enabled || c.max_file_size.enabled || c.forbidden_extensions.enabled;

  async function saveRules(confirm = false, config?: HookRulesConfig): Promise<boolean> {
    const cfg = plain(config ?? rulesForm.value);
    if (!cfg || busy.value) return false;
    if (!anyRule(cfg)) {
      // Everything off is the same as removing the rules.
      if (rules.value?.files.length) dlg.value = { kind: "rulesRemove" };
      return false;
    }
    const k = key;
    busy.value = "rules";
    rulesError.value = "";
    try {
      const r = await api.hookRulesSave(nid(), repo(), cfg, confirm);
      if (stale(k)) return false;
      if (r.needs_confirm) {
        dlg.value = { kind: "overwrite", modified: r.modified, run: () => void saveRules(true, config) };
        return false;
      }
      dlg.value = null;
      rulesBase.value = JSON.stringify(rulesForm.value);
      takeRules(r.status);
      pod.result({ id: "srv-hook-rules", wcPath: null, title: t("提交拦截规则已生效"), sub: confirm && r.modified.length ? t("手改过的文件已先备份") : undefined, ttl: 4000 });
      await Promise.all([loadFiles(), sv.loadHook()]);
      return true;
    } catch (e) {
      rulesError.value = sv.noteErr(e);
      dlg.value = null;
      return false;
    } finally {
      busy.value = "";
    }
  }
  async function removeRules(confirm = false): Promise<boolean> {
    const k = key;
    busy.value = "rules";
    try {
      const r = await api.hookRulesRemove(nid(), repo(), confirm);
      if (stale(k)) return false;
      if (r.needs_confirm) {
        dlg.value = { kind: "overwrite", modified: r.modified, run: () => void removeRules(true) };
        return false;
      }
      dlg.value = null;
      rulesForm.value = null;
      takeRules(r.status);
      pod.result({ id: "srv-hook-rules", wcPath: null, title: t("提交拦截规则已卸载"), ttl: 4000 });
      await Promise.all([loadFiles(), sv.loadHook()]);
      return true;
    } catch (e) {
      rulesError.value = sv.noteErr(e);
      dlg.value = null;
      return false;
    } finally {
      busy.value = "";
    }
  }
  /** Make sure the script is there, then open it for editing. */
  async function convert() {
    dlg.value = null;
    if ((rulesDirty.value || !rules.value?.installed) && !(await saveRules())) return;
    select(rulesScript.value, true);
  }
  /** Back to the forms; the backend backs the edited script up. */
  async function restoreTemplates() {
    const cfg = rules.value?.config;
    if (cfg) await saveRules(true, cfg);
  }

  // ---------- success message ----------
  async function saveMsg(confirm = false): Promise<boolean> {
    const st = msg.value;
    if (!st || busy.value) return false;
    const k = key;
    busy.value = "msg";
    msgError.value = "";
    const on = msgForm.value.enabled;
    try {
      if (!on && !st.installed && !st.disabled) {
        msgBase.value = JSON.stringify(msgForm.value);
        return true;
      }
      const r = on ? await api.hookMessageSave(nid(), repo(), { message: msgForm.value.message }, confirm) : await api.hookMessageRemove(nid(), repo(), confirm);
      if (stale(k)) return false;
      if (r.needs_confirm) {
        dlg.value = { kind: "overwrite", modified: r.modified, run: () => void saveMsg(true) };
        return false;
      }
      dlg.value = null;
      msgBase.value = JSON.stringify(msgForm.value);
      takeMsg(r.status);
      pod.result({ id: "srv-hook-msg", wcPath: null, title: on ? t("提交成功信息已保存") : t("已关闭提交成功信息"), ttl: 4000 });
      await loadFiles();
      return true;
    } catch (e) {
      msgError.value = sv.noteErr(e);
      dlg.value = null;
      return false;
    } finally {
      busy.value = "";
    }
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
    if (rulesDirty.value) rulesForm.value = JSON.parse(rulesBase.value) as HookRulesConfig;
    if (msgDirty.value) msgForm.value = JSON.parse(msgBase.value) as { enabled: boolean; message: string };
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
      const saved = (!editorDirty.value || (await write())) && (!rulesDirty.value || (await saveRules())) && (!msgDirty.value || (await saveMsg()));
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

  // The merge check writes into hooks/ too.
  watch(
    () => sv.hook,
    (h) => {
      if (h && key === `${nid()}\n${repo()}`) void refresh();
    },
  );

  return {
    rail, files, filesError, rules, rulesForm, rulesError, msg, msgForm, msgError, sel, script, ed, dlg, ask, busy,
    editorDirty, rulesDirty, msgDirty, dirty, isWindows, rulesScript, converted,
    entry, slot, fileNameOf, editorName, anyRule,
    load, refresh, want, select, show, openFile, newFile, createHook, samples, useDefaults, disableSample, setContent, runCheck, jumpTo, showDiff, save, write, reloadFile, overwrite, restore, toggle,
    saveRules, removeRules, convert, restoreTemplates, saveMsg, discard, answer, mayLeave,
  };
});
