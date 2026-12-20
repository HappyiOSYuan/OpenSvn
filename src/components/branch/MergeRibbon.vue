<script setup lang="ts">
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
  if (r.kind === "revert") return r.count === 1 ? `r${r.revs[0]} ${r.sourceName}` : `${r.revs.map((x) => `r${x}`).join("、")} 共 ${r.count} 个提交`;
  return r.count <= 3 && r.revs.length ? `${r.sourceName} 的 ${r.revs.map((x) => `r${x}`).join("、")}` : `${r.sourceName} 的 ${r.count} 个版本`;
});
</script>

<template>
  <div v-if="rec" :class="['mg-rib', { bad: rec.incomplete, 'ac-rib': rec.kind === 'revert' }]" role="status">
    <span class="ri"><Undo2 v-if="rec.kind === 'revert'" /><Merge v-else /></span>
    <div class="rt">
      <b>{{ rec.incomplete ? "合并没有完成" : rec.kind === "revert" ? "撤销结果，还没提交" : "合并结果，还没提交" }}</b>
      <span v-if="conflicts && !rec.incomplete" class="tag conf sm">{{ conflicts }} 个冲突</span>
    </div>
    <div class="rs">{{ rec.incomplete ? `工作副本里留下了 ${what} 已合并的部分` : what }}</div>
    <div class="ra">
      <Btn variant="out" size="xs" @click="mg.askUndo(rec.snapshotId)">{{ rec.kind === "revert" ? "退回操作前" : "撤销合并" }}</Btn>
      <Btn v-if="!rec.incomplete" variant="primary" size="xs" :disabled="conflicts > 0" @click="goto('/commit')">{{ conflicts ? "先解决冲突" : "去提交" }}</Btn>
    </div>
  </div>
</template>
