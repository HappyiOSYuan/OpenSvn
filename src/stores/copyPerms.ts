// Copy one repository's own rules to other repositories: pick, look at every change, save.
import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { CommandError, CopyMode, CopyParams, CopyPreview, CopyPrefer } from "../api/types";
import { usePodStore } from "./pod";
import { useServerStore } from "./server";
import { t } from "../i18n";

export const useCopyPermsStore = defineStore("copyPerms", () => {
  const sv = useServerStore();

  const open = ref(false);
  const node = ref("");
  const source = ref("");
  const step = ref<1 | 2>(1);
  const selected = ref<string[]>([]);
  const mode = ref<CopyMode>("merge");
  const prefer = ref<CopyPrefer>("target");
  const confirmClear = ref(false);
  const preview = shallowRef<CopyPreview | null>(null);
  const busy = ref(false);
  const saving = ref(false);
  const error = ref<CommandError | null>(null);
  const notice = ref("");
  let seq = 0;

  /** Repositories that read this authz file: a rule copied elsewhere does nothing. */
  const usedBy = computed(() => new Set([...(sv.users?.authz.used_by ?? []), ...(sv.snapshot?.shared_by ?? [])]));
  /** Own rules (`[repo:/path]`) per repository, from the saved file. */
  const ruleCount = computed(() => {
    const out = new Map<string, number>();
    for (const s of sv.snapshot?.parsed.sections ?? []) if (s.repo !== null && s.rules.length) out.set(s.repo, (out.get(s.repo) ?? 0) + s.rules.length);
    return out;
  });
  const sourceRules = computed(() => ruleCount.value.get(source.value) ?? 0);

  function start() {
    if (!sv.curRepo) return;
    seq++;
    node.value = sv.nodeId;
    source.value = sv.curRepo;
    step.value = 1;
    selected.value = [];
    mode.value = "merge";
    prefer.value = "target";
    confirmClear.value = false;
    preview.value = null;
    busy.value = saving.value = false;
    error.value = null;
    notice.value = "";
    open.value = true;
  }
  function close() {
    if (saving.value) return;
    seq++;
    open.value = false;
    preview.value = null;
  }

  const params = (): CopyParams => ({ node: node.value, source: source.value, targets: [...selected.value], mode: mode.value, prefer: prefer.value });

  /** Step 1 -> 2, and again after targets were dropped or the file changed. */
  async function check() {
    if (!selected.value.length) {
      step.value = 1;
      return;
    }
    const mine = ++seq;
    busy.value = true;
    error.value = null;
    notice.value = "";
    try {
      const p = await api.authzCopyPreview(params());
      if (mine !== seq) return;
      preview.value = p;
      step.value = 2;
    } catch (e) {
      if (mine === seq) error.value = toCommandError(e);
    } finally {
      if (mine === seq) busy.value = false;
    }
  }
  async function drop(repos: string[]) {
    selected.value = selected.value.filter((r) => !repos.includes(r));
    await check();
  }
  function back() {
    seq++;
    busy.value = false;
    error.value = null;
    notice.value = "";
    step.value = 1;
  }

  async function save() {
    const p = preview.value;
    if (!p || saving.value || busy.value) return;
    const mine = seq;
    saving.value = true;
    error.value = null;
    notice.value = "";
    try {
      const r = await api.authzCopyApply({ ...params(), baseSha256: p.base_sha256, confirmClear: confirmClear.value });
      if (mine !== seq) return;
      const n = r.targets.filter((item) => item.changes.length).length;
      saving.value = false;
      close();
      if (sv.nodeId === node.value) await sv.loadAuthz().catch(() => {});
      usePodStore().result({ id: "srv-copy-perms", wcPath: null, title: () => t("已把 {source} 的权限复制到 {n} 个仓库", { source: p.source ?? "", n }), sub: r.backup ? () => t("保存前的 authz 备份在 {backup}", { backup: r.backup ?? "" }) : "", ttl: 6000 });
    } catch (e) {
      if (mine !== seq) return;
      saving.value = false;
      const err = toCommandError(e);
      if (err.kind === "authz_changed") {
        if (sv.nodeId === node.value) await sv.loadAuthz().catch(() => {});
        await check();
        notice.value = t("权限文件在预览之后被别人改过了，已按现在的内容重新核对。请看一遍再保存。");
      } else {
        if (err.kind === "authz_locked_out") await check();
        error.value = err;
      }
    }
  }

  // The rules on screen belong to one repository of one node.
  watch(
    () => [sv.nodeId, sv.curRepo],
    () => {
      if (open.value && !saving.value && (sv.nodeId !== node.value || sv.curRepo !== source.value)) close();
    },
  );

  return { open, node, source, step, selected, mode, prefer, confirmClear, preview, busy, saving, error, notice, usedBy, ruleCount, sourceRules, start, close, check, drop, back, save };
});
