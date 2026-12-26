// Accounts and permissions of a node (the whole-node page) and the notes on accounts and
// repositories. Accounts and groups themselves come from the server store (users_list).
import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { AdminPathKind, CommandError, NoteKind, Notes, UserAccess } from "../api/types";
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
  // ---- which of those paths each repository really has (`[/path]` rules are every repository's) ----
  /** "unknown": the repository could not be read, its paths are shown as the rules have them. */
  type Kind = AdminPathKind["kind"] | "unknown";
  const kinds = ref<Record<string, Record<string, Kind>>>({});
  /** Asked since the last `staleKinds` (answered or on the way): repository + path. */
  let asked = new Set<string>();
  const queue: (() => Promise<void>)[] = [];
  let asking = 0;
  let gen = 0;
  /** The account whose rows are on screen: they stay while anything is asked again. */
  const revealed = ref<string | null>(null);
  let revealTimer = 0;
  function pump() {
    while (asking < 4 && queue.length) {
      asking++;
      void queue.shift()!().finally(() => {
        asking--;
        pump();
      });
    }
  }
  function askKinds(a: UserAccess) {
    const node = sv.nodeId;
    const mine = gen;
    for (const r of a.repos) {
      const paths = r.paths.map((p) => p.path).filter((p) => !asked.has(`${r.repo}\0${p}`));
      if (!paths.length) continue;
      for (const p of paths) asked.add(`${r.repo}\0${p}`);
      queue.push(async () => {
        if (mine !== gen) return;
        let found: [string, Kind][];
        try {
          found = (await api.repoAdminPathKinds(node, r.repo, paths)).map((x) => [x.path, x.kind]);
        } catch {
          found = paths.map((p) => [p, "unknown"]);
        }
        if (mine === gen) kinds.value = { ...kinds.value, [r.repo]: { ...kinds.value[r.repo], ...Object.fromEntries(found) } };
      });
    }
    pump();
  }
  /** Read again (the page was reloaded, authz changed): the old answers show until the new ones arrive. */
  function staleKinds() {
    gen++;
    asked = new Set();
    queue.length = 0;
    if (access.value) askKinds(access.value);
  }
  let authzSha: string | null = null;
  watch(
    () => sv.snapshot?.sha256,
    (sha) => {
      if (!sha) return;
      if (authzSha && sha !== authzSha) staleKinds();
      authzSha = sha;
    },
  );
  watch(access, (a) => {
    window.clearTimeout(revealTimer);
    if (!a) return;
    askKinds(a);
    // At most 2 s of skeleton: after that the rows show, and change when the answers arrive.
    revealTimer = window.setTimeout(() => (revealed.value = a.name), 2000);
  });
  /** `access` without the folders a repository does not have; null while that is still being asked. */
  const shown = computed<UserAccess | null>(() => {
    const a = access.value;
    if (!a) return null;
    if (revealed.value !== a.name && !a.repos.every((r) => r.paths.every((p) => kinds.value[r.repo]?.[p.path] !== undefined))) return null;
    return {
      ...a,
      repos: a.repos.map((r) => {
        if (!r.paths.length) return r;
        const paths = r.paths.map((p) => (kinds.value[r.repo]?.[p.path] === null ? { ...p, missing: true } : p));
        // A folder that is not there counts only when this repository has a rule of its own for it.
        const real = paths.filter((p) => !p.missing || p.own_section);
        const rest = paths.filter((p) => p.missing && !p.own_section);
        const summary = real.length ? "mixed" : r.access === "rw" ? "rw" : r.access === "r" ? "r" : "none";
        return { ...r, summary, paths: [...real, ...rest] };
      }),
    };
  });
  watch(shown, (a) => {
    if (a) revealed.value = a.name;
  });

  function reset() {
    gen++;
    asked = new Set();
    queue.length = 0;
    kinds.value = {};
    authzSha = null;
    revealed.value = null;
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
    pod.result({ id: "srv-user-state", wcPath: null, title: disabled ? () => t("已停用账号 {name}", { name }) : () => t("已恢复账号 {name}", { name }), sub: () => t("conf/passwd 已先备份") });
  }

  // ---- jump to a repository's permission table with the account picked ----
  const jump = ref<{ repo: string; user: string } | null>(null);

  return { notesByNode, notesOf, loadNotes, saveNote, selected, access, shown, accessError, loadAccess, staleKinds, reset, blocked, setDisabled, jump };
});
