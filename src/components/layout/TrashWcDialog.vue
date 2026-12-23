<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { CircleAlert, Info, LoaderCircle, Trash2, TriangleAlert } from "lucide-vue-next";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import { svnStatus, toCommandError, workspaceTrash } from "../../api/svn";
import type { SvnStatus, WorkspaceEntry } from "../../api/types";
import { useWorkspaceStore } from "../../stores/workspace";
import { trashName } from "../../utils/conflict";
import { t } from "../../i18n";

/** 「移到废纸篓…」的确认框：打开时读一次状态，把没提交的和没纳入版本控制的说清楚。 */
const props = defineProps<{ wc: WorkspaceEntry | null; busyReason: string }>();
const emit = defineEmits<{ close: []; trashed: [path: string] }>();

const ws = useWorkspaceStore();
type Check = { state: "reading" } | { state: "failed" } | { state: "read"; changed: number; untracked: number };
const check = ref<Check>({ state: "reading" });
const error = ref("");
const moving = ref(false);

/** Another listed working copy inside this one (the backend refuses it too). */
const inner = computed(() => {
  const p = props.wc?.path;
  if (!p) return undefined;
  return ws.list.find((w) => w.path !== p && (w.path.startsWith(`${p}/`) || w.path.startsWith(`${p}\\`)));
});

function count(list: SvnStatus[]): Check {
  const untracked = list.filter((s) => s.status === "unversioned").length;
  const changed = list.filter(
    (s) => !["unversioned", "ignored", "external"].includes(s.status) && !(s.status === "normal" && ["normal", "none"].includes(s.prop_status)) && !(s.moved_to && s.status_code === "deleted"),
  ).length;
  return { state: "read", changed, untracked };
}

let seq = 0;
watch(
  () => props.wc?.path,
  async (path) => {
    const my = ++seq;
    check.value = { state: "reading" };
    error.value = "";
    if (!path) return;
    let result: Check;
    try {
      result = count(await svnStatus(path));
    } catch {
      result = { state: "failed" };
    }
    if (my === seq) check.value = result;
  },
  { immediate: true },
);

async function confirm() {
  const p = props.wc?.path;
  if (!p || moving.value) return;
  moving.value = true;
  error.value = "";
  try {
    await workspaceTrash(p);
    emit("trashed", p);
  } catch (e) {
    error.value = toCommandError(e).message;
  } finally {
    moving.value = false;
  }
}
</script>

<template>
  <ConfirmDialog
    :open="wc !== null"
    :title="t('把 {name} 移到{trash}？', { name: wc?.name ?? '', trash: trashName() })"
    :desc="wc?.path ?? ''"
    :icon="Trash2"
    :confirm-label="t('移到{trash}', { trash: trashName() })"
    :busy="moving"
    :confirm-disabled="check.state === 'reading' || !!inner || !!busyReason"
    @confirm="confirm"
    @close="emit('close')"
  >
    <template #note>
      <div v-if="check.state === 'reading'" class="note"><LoaderCircle class="ic spin" /><span>{{ t("正在检查有没有未提交的改动…") }}</span></div>
      <div v-else-if="check.state === 'failed'" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("没能检查有没有未提交的改动") }}</b><br />{{ t("里面可能有没提交的内容，会一起移走。") }}</span></div>
      <div v-else-if="check.changed || check.untracked" class="note warn">
        <TriangleAlert class="ic" />
        <span><b>{{ t("未提交的改动 {changed} 项，未纳入版本控制的文件 {untracked} 项", { changed: check.changed, untracked: check.untracked }) }}</b><br />{{ t("这些改动没有提交，会一起移走") }}</span>
      </div>
      <div v-else class="note info"><Info class="ic" /><span>{{ t("没有未提交的改动，也没有未纳入版本控制的文件。") }}</span></div>
      <div v-if="inner" class="note red" role="alert"><CircleAlert class="ic" /><span>{{ t("里面还有列表中的另一个工作副本：{name}。请先处理它。", { name: inner.name }) }}</span></div>
      <div v-else-if="busyReason" class="note warn"><TriangleAlert class="ic" /><span>{{ busyReason }}</span></div>
      <div v-if="error" class="note red" role="alert"><CircleAlert class="ic" /><span><b>{{ t("没有移走") }}</b><br />{{ error }}</span></div>
      <p class="dlg-desc">{{ t("服务器上的仓库不受影响。") }}</p>
    </template>
  </ConfirmDialog>
</template>
