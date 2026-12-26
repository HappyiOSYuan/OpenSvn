import { defineStore } from "pinia";
import { reactive, ref } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { openTerminal, previewFile, quickLook, quickLookExport, settingsSet, terminalList, toCommandError } from "../api/svn";
import type { FilePreview, TerminalId, TerminalList } from "../api/types";
import type { Align } from "../utils/imageDiff";
import { isMacPlatform } from "../utils/extras";
import { useSettingsStore } from "./settings";
import { usePodStore } from "./pod";
import { useOpenFileStore } from "./openFile";
import { t } from "../i18n";

const IMG_KEY = "opensvn.imageCompare";
const goto = (to: string) => {
  window.location.hash = `#${to}`;
};

export type ImageMode = "side" | "slide" | "blink" | "diff";
export type ImageBg = "check" | "light" | "dark";
/** `fit` or a scale (1 = 100%). */
export type ImageZoom = "fit" | number;
/** What one entry of the quick look can be: a file on this computer, or a file of the repository at a revision. */
export interface QlItem {
  id: string;
  name: string;
  /** An absolute path on this computer. */
  local?: string;
  /** A repository file (fetched with svn export before it is shown). */
  remote?: { url: string; rev: number | null; /** The newest revision, to name the copy after when `rev` is null. */ headRev?: number | null };
  /** Where it comes from, as the panel says it: 工作副本 / r4611. */
  source: string;
}

function loadImagePrefs() {
  const d = { mode: "side" as ImageMode, bg: "check" as ImageBg, align: "c" as Align, subtle: true };
  try {
    const s = JSON.parse(localStorage.getItem(IMG_KEY) ?? "{}") as Partial<typeof d>;
    if (s.mode === "side" || s.mode === "slide" || s.mode === "blink" || s.mode === "diff") d.mode = s.mode;
    if (s.bg === "check" || s.bg === "light" || s.bg === "dark") d.bg = s.bg;
    if (s.align === "c" || s.align === "tl" || s.align === "fit") d.align = s.align;
    if (typeof s.subtle === "boolean") d.subtle = s.subtle;
  } catch {
    /* defaults */
  }
  return d;
}

/** Image comparison choices (shared by the four places that show one), the terminal, and the quick look. */
export const useExtrasStore = defineStore("extras", () => {
  const pod = usePodStore();

  // ---- image comparison ----
  const img = reactive({ ...loadImagePrefs(), zoom: "fit" as ImageZoom });
  function saveImg() {
    localStorage.setItem(IMG_KEY, JSON.stringify({ mode: img.mode, bg: img.bg, align: img.align, subtle: img.subtle }));
  }
  function setImg(patch: Partial<{ mode: ImageMode; bg: ImageBg; align: Align; subtle: boolean; zoom: ImageZoom }>) {
    Object.assign(img, patch);
    saveImg();
  }

  // ---- terminal ----
  const terminals = ref<TerminalList | null>(null);
  /** The terminal that was chosen is gone and the default was used instead (the settings say so). */
  const terminalFellBack = ref("");
  async function loadTerminals(force = false): Promise<TerminalList | null> {
    if (terminals.value && !force) return terminals.value;
    try {
      terminals.value = await terminalList();
    } catch {
      terminals.value = null;
    }
    return terminals.value;
  }
  async function setTerminal(id: TerminalId | null) {
    const settings = useSettingsStore();
    settings.terminalApp = id;
    terminalFellBack.value = "";
    try {
      await settingsSet({ terminal_app: id });
    } catch {
      /* the choice stays for this session */
    }
  }
  /** Open a folder (or the folder of a file) in the chosen terminal; says so in the status pod. */
  async function openInTerminal(dir: string, wcPath: string | null = null): Promise<boolean> {
    try {
      const r = await openTerminal(dir);
      pod.result({ wcPath, tone: "ok", title: () => t("已在{name}中打开", { name: r.name }), sub: r.dir, ttl: 2600 });
      return true;
    } catch (e) {
      const err = toCommandError(e);
      if (err.kind !== "tool_not_found") {
        pod.result({ wcPath, tone: "err", title: () => t("没能打开终端"), sub: err.message.split("\n")[0], persistent: true });
        return false;
      }
      const list = await loadTerminals(true);
      const settings = useSettingsStore();
      const chosen = list?.terminals.find((item) => item.id === settings.terminalApp)?.name ?? err.tool ?? t("终端");
      const fallback = err.candidates?.[0] ?? list?.default ?? null;
      const fbName = list?.terminals.find((item) => item.id === fallback)?.name ?? "";
      pod.result({
        wcPath,
        tone: "warn",
        persistent: true,
        title: () => t("没有找到 {chosen}", { chosen }),
        sub: () => t("可能已经卸载了，或者被移出了「应用程序」"),
        buttons: [
          ...(fallback && fbName ? [{ label: () => t("用{fbName}打开", { fbName }), kind: "secondary" as const, run: () => void useFallbackTerminal(dir, wcPath, fallback as TerminalId, chosen) }] : []),
          { label: () => t("去设置"), kind: "primary" as const, run: () => goto("/settings?section=terminal") },
        ],
      });
      return false;
    }
  }
  async function useFallbackTerminal(dir: string, wcPath: string | null, id: TerminalId, was: string) {
    await setTerminal(id);
    terminalFellBack.value = was;
    await openInTerminal(dir, wcPath);
  }

  // ---- quick look ----
  const ql = reactive({
    open: false,
    items: [] as QlItem[],
    index: 0,
    dir: "" as "" | "up" | "dn",
    loading: false,
    error: "",
    preview: null as FilePreview | null,
    /** The file the system's panel (macOS) is showing: its row is marked. */
    mark: "" as string,
    /** Where the panel grows from (a point in the window). */
    from: null as { x: number; y: number } | null,
  });
  const exported = new Map<string, string>();
  let qlSeq = 0;
  let markOff: (() => void) | null = null;

  async function localPath(item: QlItem): Promise<string> {
    if (item.local) return item.local;
    const key = `${item.remote?.url}@${item.remote?.rev ?? ""}`;
    const hit = exported.get(key);
    if (hit) return hit;
    if (!item.remote) throw new Error(t("没有可看的文件"));
    const { url, rev } = item.remote;
    const id = pod.task({ wcPath: null, title: () => t("正在取 {name}", { name: item.name }), sub: () => t("{cmd}，取完交给{viewer}", { cmd: rev != null ? `svn cat -r ${rev}` : "svn cat", viewer: isMacPlatform() ? t("系统快速查看") : t("预览面板") }), sideText: undefined });
    try {
      const r = await runWithAuth((c) => quickLookExport(url, rev ?? undefined, c));
      exported.set(key, r.path);
      return r.path;
    } finally {
      pod.clear(id);
    }
  }

  function watchMark() {
    markOff?.();
    let armed = false;
    const blur = () => (armed = true);
    const focus = () => {
      if (armed) clearMark();
    };
    window.addEventListener("blur", blur);
    window.addEventListener("focus", focus);
    const item = window.setTimeout(clearMark, 5 * 60_000);
    markOff = () => {
      window.removeEventListener("blur", blur);
      window.removeEventListener("focus", focus);
      window.clearTimeout(item);
      markOff = null;
    };
  }
  function clearMark() {
    ql.mark = "";
    markOff?.();
  }

  /** Space on a file. macOS: the system's Quick Look; elsewhere the panel inside the window. */
  async function quickLookOpen(items: QlItem[], index = 0, from: { x: number; y: number } | null = null) {
    if (!items.length) return;
    const item = items[Math.max(0, Math.min(items.length - 1, index))];
    if (isMacPlatform()) {
      try {
        const path = await localPath(item);
        ql.mark = item.id;
        await quickLook([path]);
        watchMark();
      } catch (e) {
        ql.mark = "";
        pod.result({ wcPath: null, tone: "err", title: () => t("没能快速查看"), sub: toCommandError(e).message.split("\n")[0], persistent: true });
      }
      return;
    }
    ql.items = items;
    ql.index = Math.max(0, Math.min(items.length - 1, index));
    ql.dir = "";
    ql.from = from;
    ql.open = true;
    void loadPreview();
  }
  async function loadPreview() {
    const item = ql.items[ql.index];
    if (!item) return;
    const seq = ++qlSeq;
    ql.loading = true;
    ql.error = "";
    ql.preview = null;
    try {
      const path = await localPath(item);
      const p = await previewFile(path);
      if (seq === qlSeq) ql.preview = p;
    } catch (e) {
      if (seq === qlSeq) ql.error = toCommandError(e).message.split("\n")[0];
    } finally {
      if (seq === qlSeq) ql.loading = false;
    }
  }
  function quickLookStep(d: 1 | -1) {
    const n = Math.max(0, Math.min(ql.items.length - 1, ql.index + d));
    if (n === ql.index) return;
    ql.index = n;
    ql.dir = d > 0 ? "dn" : "up";
    void loadPreview();
  }
  function quickLookClose() {
    ql.open = false;
    qlSeq++;
  }
  /** The file the panel (or the system's panel) shows, opened with the default application. */
  async function openDefault(item: QlItem | undefined) {
    if (!item) return;
    const open = useOpenFileStore().open;
    if (item.local) await open([{ name: item.name, local: item.local }]);
    else if (item.remote) await open([{ name: item.name, url: item.remote.url, rev: item.remote.rev ?? item.remote.headRev ?? null }]);
  }

  /** Image rows whose size or format changed (known once the comparison was opened): key = working copy + path. */
  const imgChanged = reactive<Record<string, boolean>>({});
  return {
    imgChanged,
    img,
    setImg,
    terminals,
    terminalFellBack,
    loadTerminals,
    setTerminal,
    openInTerminal,
    ql,
    quickLookOpen,
    quickLookStep,
    quickLookClose,
    openDefault,
    clearMark,
  };
});
