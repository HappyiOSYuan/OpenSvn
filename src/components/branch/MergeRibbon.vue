<script setup lang="ts">
import { t, listText } from "../../i18n";
import { Merge, Undo2 } from "lucide-vue-next";
import { computed } from "vue";
import { useBranchStore, goto } from "../../stores/branch";
import { useMergeStore } from "../../stores/merge";
import { useWcStore } from "../../stores/wc";
import { categoryOf } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import "../../styles/branch.css";

/** 合并结果条（branches handoff 2.7）：合并结果是一批没提交的本地改动，条一直在，到提交成功或撤销为止。 */
const mg = useMergeStore();
const br = useBranchStore();
const wc = useWcStore();

const rec = computed(() => mg.recordOf(br.path));
const conflicts = computed(() => (wc.snap(br.path)?.items ?? []).filter((s) => categoryOf(s) === "conflict").length);
const what = computed(() => {
  const r = rec.value;
  if (!r) return "";
  if (r.kind === "revert") return r.count === 1 ? `r${r.revs[0]} ${r.sourceName}` : t("{revs} 共 {count} 个提交", { revs: listText(r.revs.map((x) => `r${x}`)), count: r.count });
  return r.count <= 3 && r.revs.length ? t("{source} 的 {revs}", { source: r.sourceName, revs: listText(r.revs.map((x) => `r${x}`)) }) : t("{source} 的 {n} 个版本", { source: r.sourceName, n: r.count });
});
</script>

<template>
  <div v-if="rec" :class="['mg-rib', { bad: rec.incomplete, 'ac-rib': rec.kind === 'revert' }]" role="status">
    <span class="ri"><Undo2 v-if="rec.kind === 'revert'" /><Merge v-else /></span>
    <div class="rt">
      <b>{{ rec.incomplete ? t("合并没有完成") : rec.kind === "revert" ? t("撤销结果，还没提交") : t("合并结果，还没提交") }}</b>
      <span v-if="conflicts && !rec.incomplete" class="tag conf sm">{{ t('{conflicts} 个冲突', { conflicts }) }}</span>
    </div>
    <div class="rs">{{ rec.incomplete ? t("工作副本里留下了 {what} 已合并的部分", { what }) : what }}</div>
    <div class="ra">
      <Btn variant="out" size="xs" @click="mg.askUndo(rec.snapshotId)">{{ rec.kind === "revert" ? t("退回操作前") : t("撤销合并") }}</Btn>
      <Btn v-if="!rec.incomplete" variant="primary" size="xs" :disabled="conflicts > 0" @click="goto('/commit')">{{ conflicts ? t("先解决冲突") : t("去提交") }}</Btn>
    </div>
  </div>
</template>
