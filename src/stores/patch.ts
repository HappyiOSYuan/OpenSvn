import { defineStore } from "pinia";
import { computed, reactive, ref } from "vue";
import { openDialog, revealInFolder, saveTextFile } from "../api/bridge";
import { runWithAuth } from "../api/runWithAuth";
import { svnPatchApply, svnPatchCleanRejects, svnPatchCreate, svnPatchPreview, svnPatchUndo, toCommandError } from "../api/svn";
import type { PatchApplied, PatchCreated, PatchPreview, PatchSource } from "../api/types";
import { fileManagerName, trashName } from "../utils/conflict";
import { formatSize } from "../utils/format";
import { useBranchStore } from "./branch";
import { usePodStore } from "./pod";
import { useSettingsStore } from "./settings";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { t } from "../i18n";

const nameOf = (p: string) => p.split(/[/\\]/).pop() || p;
const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));
const reduced = () => document.documentElement.classList.contains("rm");

export type SaveKind = "wc" | "rev" | "cmp";

/** 补丁（2.2.0）：保存为补丁的对话框、应用补丁的面板、打不上的 .rej、拖入。 */
export const usePatchStore = defineStore("patch", () => {
  const pod = usePodStore();
  const wc = useWcStore();
  const ws = useWorkspaceStore();
  const tm = useTmStore();
  const settings = useSettingsStore();
  const br = useBranchStore();
  const path = computed(() => ws.currentPath ?? "");

  // ---------------------------------------------------------------- 保存为补丁
  const save = reactive({
    open: false,
    kind: "wc" as SaveKind,
    /** What is written; `targets` is narrowed by the check boxes of a working-copy patch. */
    source: {} as PatchSource,
    /** Shown in the title and the description. */
    label: "",
    desc: "",
    defaultName: "patch.patch",
    git: false,
    phase: "idle" as "idle" | "loading" | "ready" | "error",
    error: "",
    data: null as PatchCreated | null,
    checked: [] as string[],
    saving: false,
    saveError: "",
  });

  /** The diff view ignores something: the patch is still complete (the dialog says so). */
  const optsOn = computed(() => settings.diffOptions.ignore_space || settings.diffOptions.ignore_eol);

  /** Targets may be empty: all local changes. */
  async function openSave(o: { kind: SaveKind; source: PatchSource; label?: string; desc: string; defaultName: string }) {
    if (!path.value || save.open) return;
    Object.assign(save, { open: true, kind: o.kind, source: o.source, label: o.label ?? "", desc: o.desc, defaultName: o.defaultName, git: false, phase: "loading", error: "", data: null, checked: [], saving: false, saveError: "" });
    try {
      const d = await runWithAuth((c) => svnPatchCreate(path.value, o.source, false, c));
      save.data = d;
      save.checked = d.files.map((f) => f.path);
      save.phase = "ready";
    } catch (e) {
      save.error = toCommandError(e).message;
      save.phase = "error";
    }
  }
  function closeSave() {
    if (save.saving) return;
    save.open = false;
  }
  const checkedFiles = computed(() => (save.data?.files ?? []).filter((f) => save.checked.includes(f.path)));
  const totals = computed(() => ({ added: checkedFiles.value.reduce((n, f) => n + f.added, 0), removed: checkedFiles.value.reduce((n, f) => n + f.removed, 0) }));
  const secretHit = computed(() => (save.data?.secrets ?? []).find((s) => save.checked.includes(s.file)) ?? null);
  const saveCommand = computed(() => {
    const src = save.source;
    const git = save.git ? " --git" : "";
    if (src.revision != null) return `svn diff${git} -c ${src.revision} ^/${br.cur.full}`;
    if (src.compare) return `svn diff${git} -r ${src.compare.rev_a}:${src.compare.rev_b}${src.compare.target && src.compare.target !== "." ? ` ${src.compare.target}` : ""}`;
    const n = save.checked.length;
    const all = !save.source.targets?.length && n === (save.data?.files.length ?? 0);
    return `svn diff${git}${all ? "" : ` ${n === 1 ? save.checked[0] : t("<{n} 个文件>", { n })}`}`;
  });
  const canSave = computed(() => save.phase === "ready" && !save.saving && save.checked.length > 0);
  function toggleFile(p: string) {
    save.checked = save.checked.includes(p) ? save.checked.filter((x) => x !== p) : [...save.checked, p];
  }
  /** Read the patch again for the final choice (files, git format) and ask where to write it. */
  async function runSave() {
    if (!canSave.value) return;
    save.saving = true;
    save.saveError = "";
    try {
      const src: PatchSource = save.kind === "wc" ? { targets: save.checked.length === (save.data?.files.length ?? 0) && !save.source.targets?.length ? undefined : [...save.checked] } : save.source;
      const d = await runWithAuth((c) => svnPatchCreate(path.value, src, save.git, c));
      const to = await saveTextFile({ text: d.text, defaultName: save.defaultName, title: t("保存补丁") });
      if (!to) {
        save.saving = false;
        return;
      }
      save.saving = false;
      save.open = false;
      pod.result({
        wcPath: path.value,
        tone: "ok",
        title: () => t("已保存补丁 {name}", { name: nameOf(to) }),
        sub: () => t("{n} 个文件，{size}", { n: d.files.length, size: formatSize(new Blob([d.text]).size) }),
        buttons: [{ label: () => t("在{name}中显示", { name: fileManagerName() }), kind: "secondary", run: () => void revealInFolder(to) }],
        ttl: 6000,
      });
    } catch (e) {
      save.saving = false;
      save.saveError = toCommandError(e).message;
    }
  }

  // ---------------------------------------------------------------- 应用补丁
  const apply = reactive({
    open: false,
    leaving: false,
    file: "",
    phase: "idle" as "idle" | "checking" | "ready" | "bad" | "error",
    preview: null as PatchPreview | null,
    error: "",
    /** null: let the backend find the level. */
    strip: null as number | null,
    reverse: false,
    running: false,
  });
  let seq = 0;
  async function check() {
    const my = ++seq;
    apply.phase = "checking";
    try {
      const p = await svnPatchPreview(path.value, apply.file, apply.strip, apply.reverse);
      if (my !== seq) return;
      apply.preview = p;
      if (apply.strip == null) apply.strip = p.strip;
      apply.phase = p.is_patch ? "ready" : "bad";
    } catch (e) {
      if (my !== seq) return;
      apply.error = toCommandError(e).message;
      apply.phase = "error";
    }
  }
  async function openApply(file?: string) {
    if (!path.value || apply.open) return;
    let f = file;
    if (!f) {
      const picked = await openDialog({ title: t("选择补丁文件"), filters: [{ name: t("补丁"), extensions: ["patch", "diff"] }, { name: t("所有文件"), extensions: ["*"] }] });
      f = typeof picked === "string" ? picked : undefined;
    }
    if (!f) return;
    Object.assign(apply, { open: true, leaving: false, file: f, phase: "checking", preview: null, error: "", strip: null, reverse: false, running: false });
    await check();
  }
  /** "换一个文件…" */
  async function chooseOther() {
    const picked = await openDialog({ title: t("选择补丁文件"), filters: [{ name: t("补丁"), extensions: ["patch", "diff"] }, { name: t("所有文件"), extensions: ["*"] }] });
    if (typeof picked !== "string") return;
    Object.assign(apply, { file: picked, preview: null, error: "", strip: null, reverse: false });
    await check();
  }
  function closeApply() {
    if (apply.running) return;
    apply.open = false;
    seq++;
  }
  function setStrip(n: number) {
    if (apply.strip === n || apply.phase === "checking") return;
    apply.strip = n;
    void check();
  }
  function setReverse(on: boolean) {
    if (apply.reverse === on || apply.phase === "checking") return;
    apply.reverse = on;
    void check();
  }
  const canApply = computed(() => apply.phase === "ready" && !apply.running && !!apply.preview && apply.preview.applicable > 0 && apply.preview.missing === 0);

  /** Files the last applied patch touched: row tags and the .rej notes. */
  const results = reactive<Record<string, { wc: string; name: string; rejects: Record<string, { rej: string; hunks: PatchApplied["files"][number]["rejected_hunks"] }>; snapshotId: string | null; touched: string[] }>>({});
  const rejectOf = (wcPath: string, file: string) => results[wcPath]?.rejects[file] ?? null;

  async function runApply() {
    if (!canApply.value) return;
    const wcPath = path.value;
    const name = nameOf(apply.file);
    const pv = apply.preview!;
    apply.running = true;
    apply.leaving = !reduced();
    const id = `patch-run:${wcPath}`;
    await sleep(reduced() ? 0 : 200);
    apply.open = false;
    pod.task({ id, wcPath, title: () => t("正在应用补丁"), sub: () => t("时光机正在存一份"), sideText: () => t("正在应用补丁…") });
    try {
      const r = await svnPatchApply(wcPath, apply.file, apply.strip, apply.reverse);
      pod.clear(id);
      const rej: Record<string, { rej: string; hunks: PatchApplied["files"][number]["rejected_hunks"] }> = {};
      for (const f of r.files) {
        if (!f.rejected) continue;
        rej[f.path] = { rej: r.rejects.find((x) => x.startsWith(f.path)) ?? `${f.path}.svnpatch.rej`, hunks: f.rejected_hunks };
      }
      const touched = r.files.filter((f) => !f.missing).map((f) => f.path);
      results[wcPath] = { wc: wcPath, name, rejects: rej, snapshotId: r.snapshot_id, touched };
      const sub = r.rejected_hunks ? () => t("改了 {changed} 个文件，{rejected_hunks} 处没打上", { changed: r.changed, rejected_hunks: r.rejected_hunks }) : () => t("改了 {changed} 个文件", { changed: r.changed });
      if (r.snapshot_id) {
        pod.undo({ wcPath, title: () => t("已应用补丁 {name}", { name }), sub, onUndo: () => void undoApply(wcPath, r.snapshot_id!), onView: () => void tm.openDrawer({ snapId: r.snapshot_id! }), viewLabel: () => t("在时光机里看") });
      } else pod.result({ wcPath, tone: r.rejected_hunks ? "warn" : "ok", title: () => t("已应用补丁 {name}", { name }), sub });
      await wc.refresh(wcPath);
      const view = useWsViewStore();
      const first = Object.keys(rej)[0] ?? touched[0];
      if (first) {
        view.selected = [first];
        view.focus = first;
        view.anchor = first;
      }
      const done = touched.filter((p) => !rej[p]);
      if (done.length) tm.mark(done.map((p) => ({ path: p, label: t("已打补丁") })));
      view.stamp++;
    } catch (e) {
      pod.clear(id);
      pod.result({ wcPath, tone: "err", title: () => t("没能应用补丁"), sub: toCommandError(e).message, persistent: true });
    } finally {
      apply.running = false;
      apply.leaving = false;
    }
    void pv;
  }
  async function undoApply(wcPath: string, snapshotId: string) {
    const n = results[wcPath]?.touched.length ?? 0;
    try {
      await svnPatchUndo(wcPath, snapshotId);
      delete results[wcPath];
      pod.result({ wcPath, tone: "ok", title: () => t("已退回到打补丁之前"), sub: () => t("{n} 个文件回到了原来的样子", { n }), ttl: 3000 });
    } catch (e) {
      pod.result({ wcPath, tone: "err", title: () => t("没能退回"), sub: toCommandError(e).message, persistent: true });
    }
    await wc.refresh(wcPath);
    useWsViewStore().stamp++;
  }

  /** 删除 .rej：移到废纸篓。 */
  async function cleanReject(wcPath: string, file: string) {
    const r = results[wcPath]?.rejects[file];
    if (!r) return;
    try {
      await svnPatchCleanRejects(wcPath, [r.rej]);
      delete results[wcPath].rejects[file];
      pod.result({ wcPath, tone: "ok", title: () => t("已把 {name} 移到{name2}", { name: nameOf(r.rej), name2: trashName() }), ttl: 4000 });
    } catch (e) {
      pod.result({ wcPath, tone: "err", title: () => t("没能删除"), sub: toCommandError(e).message, persistent: true });
    }
  }

  // ---------------------------------------------------------------- 拖入
  const dropping = ref(false);
  /** A dropped file: a patch opens the preview; anything else says why not. */
  async function dropped(file: string) {
    dropping.value = false;
    if (!path.value) return;
    if (!/\.(patch|diff)$/i.test(file)) {
      pod.result({ wcPath: path.value, tone: "warn", title: () => t("只能拖入补丁文件"), sub: () => t("{name} 不是 .patch 或 .diff 文件", { name: nameOf(file) }), persistent: true });
      return;
    }
    if (apply.open) {
      Object.assign(apply, { file, preview: null, error: "", strip: null, reverse: false });
      await check();
      return;
    }
    await openApply(file);
  }

  return { save, openSave, closeSave, checkedFiles, totals, secretHit, saveCommand, canSave, toggleFile, runSave, apply, openApply, chooseOther, closeApply, setStrip, setReverse, canApply, runApply, check, results, rejectOf, cleanReject, dropping, dropped, optsOn, path };
});
