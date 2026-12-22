// Accounts and permissions of a node (the whole-node page) and the notes on accounts and
// repositories. Accounts and groups themselves come from the server store (users_list).
import { defineStore } from "pinia";
import { ref } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { CommandError, NoteKind, Notes, UserAccess } from "../api/types";
import { usePodStore } from "./pod";
import { useServerStore } from "./server";
import { t } from "../i18n";

const EMPTY: Notes = { users: {}, repos: {}, warning: null };

export const usePeopleStore = defineStore("people", () => {
  const sv = useServerStore();
  const pod = usePodStore();

  // ---- notes ----
  const notesByNode = ref<Record<string, Notes>>({});
  const notesOf = (node: string): Notes => notesByNode.value[node] ?? EMPTY;
  async function loadNotes(node: string) {
    try {
      const n = await api.notesGet(node);
      notesByNode.value = { ...notesByNode.value, [node]: n };
    } catch {
      // Notes are extra text: the pages work without them.
    }
  }
  /** Rejects with the CommandError; the editor shows it. */
  async function saveNote(node: string, kind: NoteKind, name: string, text: string) {
    const n = await api.noteSet(node, kind, name, text);
    notesByNode.value = { ...notesByNode.value, [node]: n };
  }

  // ---- one account across repositories ----
  const selected = ref<string | null>(null);
  const access = ref<UserAccess | null>(null);
  const accessError = ref<CommandError | null>(null);
  let seq = 0;
  async function loadAccess(name: string | null) {
    const mine = ++seq;
    if (access.value?.name !== name) access.value = null;
    accessError.value = null;
    if (!name) return;
    try {
      const a = await api.userAccess(sv.nodeId, name);
      if (mine === seq) access.value = a;
    } catch (e) {
      if (mine === seq) accessError.value = toCommandError(e);
    }
  }
  function reset() {
    seq++;
    selected.value = null;
    access.value = null;
    accessError.value = null;
    blocked.value = null;
  }

  // ---- disable / enable ----
  /** Why the last disable was refused (the backend names the repositories). */
  const blocked = ref<{ user: string; message: string } | null>(null);
  async function setDisabled(name: string, disabled: boolean) {
    const node = sv.nodeId;
    blocked.value = null;
    try {
      await (disabled ? api.userDisable(node, name) : api.userEnable(node, name));
    } catch (e) {
      const err = toCommandError(e);
      if (err.kind !== "authz_locked_out") throw e;
      blocked.value = { user: name, message: err.message };
      return;
    }
    await sv.loadUsers();
    if (selected.value === name) await loadAccess(name);
    pod.result({ id: "srv-user-state", wcPath: null, title: disabled ? t("已停用账号 {name}", { name }) : t("已恢复账号 {name}", { name }), sub: t("conf/passwd 已先备份") });
  }

  // ---- jump to a repository's permission table with the account picked ----
  const jump = ref<{ repo: string; user: string } | null>(null);

  return { notesByNode, notesOf, loadNotes, saveNote, selected, access, accessError, loadAccess, reset, blocked, setDisabled, jump };
});
