<script setup lang="ts">
import { t } from "../../i18n";
import { Merge, Undo2 } from "lucide-vue-next";
import { computed } from "vue";
import { useMergeStore } from "../../stores/merge";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { categoryOf, splitPath } from "../../utils/wc";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import SnapNote from "../timemachine/SnapNote.vue";

/** 撤销合并确认（branches handoff 2.7，440 宽）：revert 全部合并带来的改动，删掉合并新增的文件。 */
const mg = useMergeStore();
const wc = useWcStore();
const ws = useWorkspaceStore();

const items = computed(() =>
  (wc.snap(ws.currentPath)?.items ?? [])
    .filter((s) => (s.status_code || s.status) !== "unversioned" && categoryOf(s) !== null)
    .map((s) => {
      const root = s.path === "." || s.path === "";
      const added = (s.status_code || s.status) === "added";
      const tag = root && s.prop_status !== "none" ? ("mergeinfo" as const) : added ? ("delete" as const) : null;
      return { path: s.path, name: root ? t("根目录") : splitPath(s.path).name, tag, added };
    }),
);
const added = computed(() => items.value.filter((i) => i.added).length);
const desc = computed(() => {
  const base = `${mg.undo.baseName} r${mg.undo.baseRev ?? ""}`.trim();
  const n = items.value.length;
  if (mg.undo.revert) return t("工作副本回到撤销 {revText} 之前的样子（{base}，没有本地改动）。撤销带来的 {n} 处改动会被还原。", { revText: mg.undo.revText, base, n });
  return added.value
    ? t("工作副本回到合并前的样子（{base}，没有本地改动）。合并带来的 {n} 处改动会被还原，新增的 {added} 个文件会删除。", { base, n, added: added.value })
    : t("工作副本回到合并前的样子（{base}，没有本地改动）。合并带来的 {n} 处改动会被还原。", { base, n });
});
</script>

<template>
  <ConfirmDialog :open="mg.undo.open" :title="mg.undo.revert ? t('退回到撤销之前？') : t('撤销这次合并？')" :desc="desc" :icon="Undo2" :confirm-label="mg.undo.revert ? t('退回操作前') : t('撤销合并')" :busy="mg.undo.busy" @confirm="mg.doUndo()" @close="mg.closeUndo()">
    <div v-for="i in items" :key="i.path" :class="['mfile', i.added && 'del']">
      <Merge v-if="i.tag === 'mergeinfo'" class="ic sm" />
      <span class="mfile-name trunc">{{ i.name }}</span>
      <span v-if="i.tag" :class="['tag', 'sm', i.tag === 'delete' ? 'conf' : 'pri']" style="margin-left: auto">{{ i.tag === "delete" ? t("删除") : t("合并信息") }}</span>
    </div>
    <template #note>
      <SnapNote kind="info" icon="archive">{{ mg.undo.revert ? t("退回前时光机会再存一份当前内容，你在撤销之后改过的地方（比如解决冲突时的修改）也能找回。") : t("撤销前会把当前内容先存进时光机。你在合并之后改过的地方（比如解决冲突时的修改）也能从时光机找回。") }}</SnapNote>
    </template>
  </ConfirmDialog>
</template>
