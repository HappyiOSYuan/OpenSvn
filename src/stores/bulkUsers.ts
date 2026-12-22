// Many accounts at once: paste or read a list, check it line by line, write, show the new
// passwords once. Passwords live only here and are dropped when the dialog closes.
import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { saveTextFile } from "../api/bridge";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { CommandError, UserImportPreview, UserImportResult } from "../api/types";
import { createdRows, decodeList, passwordFile } from "../utils/bulkList";
import { copyText } from "../utils/clipboard";
import { usePeopleStore } from "./people";
import { useServerStore } from "./server";
import { t } from "../i18n";

const MAX_BYTES = 512 * 1024;
const MAX_ROWS = 2000;

export const useBulkUsersStore = defineStore("bulkUsers", () => {
  const sv = useServerStore();

  const open = ref(false);
  const node = ref("");
  const nodeName = ref("");
  const step = ref<1 | 2 | 3 | 4>(1);
  const input = ref<"paste" | "file">("paste");
  const pasted = ref("");
  const file = shallowRef<{ name: string; text: string; encoding: string; garbled: boolean } | null>(null);
  const fileError = ref("");
  const preview = shallowRef<UserImportPreview | null>(null);
  const existing = ref<"skip" | "add">("skip");
  const skipInvalid = ref(false);
  const busy = ref(false);
  const error = ref<CommandError | null>(null);
  const notice = ref("");
  const result = shallowRef<UserImportResult | null>(null);
  /** The passwords were copied (all of them) or saved to a file. */
  const kept = ref(false);
  const warnClose = ref(false);
  /** The window or the app wants to close and waits for the answer. */
  const closing = ref(false);
  let seq = 0;

  const text = computed(() => (input.value === "paste" ? pasted.value : (file.value?.text ?? "")));
  const tooBig = computed(() => {
    if (new Blob([text.value]).size > MAX_BYTES) return t("内容太大：最多 {MAX_BYTES} KB，请分几次导入。", { MAX_BYTES: MAX_BYTES / 1024 });
    // One line may be a header.
    const lines = text.value.split("\n").filter((l) => l.trim()).length;
    return lines > MAX_ROWS + 1 ? t("行数太多：一次最多 {MAX_ROWS} 个用户，这里有 {lines} 行，请分几次导入。", { MAX_ROWS, lines }) : "";
  });
  const rows = computed(() => {
    if (!result.value) return [];
    const notes = new Map(preview.value?.rows.map((r) => [r.line, r.note]));
    return createdRows(result.value, (line) => notes.get(line) ?? "");
  });
  const unkept = computed(() => open.value && step.value === 4 && !!result.value?.created.length && !kept.value);

  function wipe() {
    seq++;
    step.value = 1;
    input.value = "paste";
    pasted.value = "";
    file.value = null;
    fileError.value = "";
    preview.value = null;
    existing.value = "skip";
    skipInvalid.value = false;
    busy.value = false;
    error.value = null;
    notice.value = "";
    result.value = null;
    kept.value = false;
    warnClose.value = false;
    closing.value = false;
  }
  function start() {
    wipe();
    node.value = sv.nodeId;
    nodeName.value = sv.node?.name ?? t("这台电脑");
    open.value = true;
  }

  function answer(proceed: boolean) {
    closing.value = false;
    if (window.opensvn?.closeAnswer) window.opensvn.closeAnswer(proceed);
    else if (proceed) window.close();
  }
  function close(force = false) {
    if (step.value === 3) return;
    if (!force && unkept.value) {
      warnClose.value = true;
      return;
    }
    const resume = closing.value;
    open.value = false;
    wipe();
    if (resume) answer(true);
  }
  /** The user stays: a pending quit is called off. */
  function stay() {
    warnClose.value = false;
    if (closing.value) answer(false);
  }

  async function pickFile(f: File) {
    fileError.value = "";
    file.value = null;
    // GBK is shorter than the UTF-8 the backend measures, UTF-16 is longer.
    if (f.size > MAX_BYTES * 2) {
      fileError.value = t("文件太大：最多 {MAX_BYTES} KB，请分几次导入。", { MAX_BYTES: MAX_BYTES / 1024 });
      return;
    }
    const mine = seq;
    try {
      const d = decodeList(new Uint8Array(await f.arrayBuffer()));
      if (mine === seq) file.value = { name: f.name, ...d };
    } catch (e) {
      if (mine === seq) fileError.value = e instanceof Error ? e.message : String(e);
    }
  }

  /** Step 1 -> 2, and again after the files changed under us. */
  async function check() {
    if (busy.value || !text.value.trim() || tooBig.value) return;
    const mine = seq;
    busy.value = true;
    error.value = null;
    try {
      const p = await api.usersImportPreview(node.value, text.value);
      if (mine !== seq) return;
      preview.value = p;
      step.value = 2;
    } catch (e) {
      if (mine === seq) error.value = toCommandError(e);
    } finally {
      if (mine === seq) busy.value = false;
    }
  }

  async function run() {
    const p = preview.value;
    if (!p || busy.value) return;
    const mine = seq;
    busy.value = true;
    error.value = null;
    notice.value = "";
    step.value = 3;
    try {
      const r = await api.usersImportApply({ node: node.value, text: text.value, passwdSha256: p.passwd_sha256, authzSha256: p.authz_sha256, existing: existing.value, skipInvalid: skipInvalid.value });
      if (mine !== seq) return;
      result.value = r;
      // The list may hold passwords: it is no longer needed.
      pasted.value = "";
      file.value = null;
      step.value = 4;
      busy.value = false;
      void refresh();
    } catch (e) {
      if (mine !== seq) return;
      const err = toCommandError(e);
      step.value = 2;
      busy.value = false;
      if (err.kind === "authz_changed") {
        await check();
        if (mine === seq) notice.value = t("账号或权限文件在预览之后被别人改过了，已按现在的内容重新核对。请看一遍再导入。");
      } else error.value = err;
    }
  }

  /** The new accounts show up on the page behind, if it still shows this node. */
  async function refresh() {
    if (sv.nodeId !== node.value) return;
    void usePeopleStore().loadNotes(node.value);
    await Promise.all([sv.loadUsers(), sv.loadAuthz()]).catch(() => {});
  }

  function markKept() {
    kept.value = true;
    stay();
  }
  async function copyAll() {
    await copyText(rows.value.map((r) => `${r.name}\t${r.password}`).join("\n"));
    markKept();
  }
  async function saveFile() {
    error.value = null;
    const d = new Date();
    const stamp = `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, "0")}${String(d.getDate()).padStart(2, "0")}`;
    const f = passwordFile(rows.value, stamp);
    try {
      if (await saveTextFile({ text: f.text, defaultName: f.name, title: t("保存新账号密码") })) markKept();
    } catch (e) {
      error.value = toCommandError(e);
    }
  }

  // Closing the window, quitting and restart-to-update wait while passwords would be lost.
  window.addEventListener("beforeunload", (ev) => {
    if (!open.value || (step.value !== 3 && !unkept.value)) return;
    ev.preventDefault();
    ev.returnValue = false;
    // Being written: nothing to ask, the window just stays.
    if (step.value === 3) return void window.setTimeout(() => window.opensvn?.closeAnswer?.(false), 0);
    closing.value = true;
    warnClose.value = true;
  });

  // Another node was picked before anything was written: the list was checked against the old one.
  watch(
    () => sv.nodeId,
    (id) => {
      if (open.value && step.value < 3 && id !== node.value) close(true);
    },
  );

  return {
    open, node, nodeName, step, input, pasted, file, fileError, preview, existing, skipInvalid, busy, error, notice, result, kept, warnClose, closing,
    text, tooBig, rows, unkept,
    start, close, stay, pickFile, check, run, copyAll, saveFile,
  };
});
