<script setup lang="ts">
import { t, clauses } from "../../../i18n";
import { FilePenLine } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useFilesStore } from "../../../stores/files";
import { useWcStore } from "../../../stores/wc";
import { fmtSize, kindOf, nameOf, parentOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; missing: string }>();
const files = useFilesStore();
const wcs = useWcStore();
const chosen = ref<string | null>(null);
const busy = ref(false);
const name = computed(() => nameOf(props.missing));

interface Cand { path: string; name: string; why: string; same: boolean; rank: number; size: number | null }
const cands = computed<Cand[]>(() => {
  const un = (wcs.snap(props.wc)?.items ?? []).filter((s) => s.status === "unversioned" && s.kind !== "dir");
  const known = new Map(files.of(props.wc).pairs.filter((p) => p.missing === props.missing).map((p) => [p.untracked, p.confidence]));
  const dir = parentOf(props.missing);
  const out: Cand[] = un.map((s) => {
    const conf = known.get(s.path);
    const sameDir = parentOf(s.path) === dir;
    const where = sameDir ? t("同目录") : parentOf(s.path) ? parentOf(s.path) : t("根目录");
    const same = conf === "same_content";
    const why = same ? clauses([where, t("大小相同"), t("内容一致")]) : conf === "similar_name" ? clauses([where, s.size != null ? t("名称相近（{size}）", { size: fmtSize(s.size) }) : t("名称相近")]) : clauses(s.size != null ? [where, fmtSize(s.size)] : [where]);
    return { path: s.path, name: nameOf(s.path), why, same, rank: same ? 0 : conf ? 1 : sameDir ? 2 : 3, size: s.size ?? null };
  });
  return out.sort((a, b) => a.rank - b.rank || a.name.localeCompare(b.name, "zh-CN"));
});
async function submit() {
  if (!chosen.value) return;
  busy.value = true;
  const ok = await files.fixRename(props.wc, props.missing, chosen.value);
  if (ok) files.closeDialog();
  else busy.value = false;
}
</script>

<template>
  <Dialog :open="true" :title="t('把 {name} 配对为改名', { name })" :icon="FilePenLine" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">{{ t("选它改名后的文件。OpenSvn 会先把新文件挪开，执行 svn move {name} → 新名称，再把新文件的内容写回，所以历史接得上、内容也不丢。", { name }) }}</p>
    <div class="dpick" role="radiogroup" :aria-label="t('改名后的文件')">
      <button v-for="c in cands" :key="c.path" type="button" :class="['cand', { on: chosen === c.path }]" role="radio" :aria-checked="chosen === c.path" @click="chosen = c.path">
        <span :class="['radio', { on: chosen === c.path }]" />
        <component :is="kindOf({ kind: 'file', name: c.name, status: 'unversioned', external: false })[1]" class="ficon" />
        <span class="grow"><div class="nm2 trunc">{{ c.name }}</div><div class="why">{{ c.why }}</div></span>
        <span v-if="c.same" class="tag ok sm">{{ t("内容一致") }}</span>
      </button>
      <div v-if="!cands.length" class="none-t" style="padding: 12px">{{ t("没有未跟踪的文件可以配对。") }}</div>
    </div>
    <div class="note info"><span>{{ t("内容不一致也可以配对：svn 会记成「改名后又修改」，提交时一起看到差异。") }}</span></div>
    <template #footer>
      <Btn variant="out" @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="busy" :disabled="!chosen" @click="submit">{{ t("配对为改名") }}</Btn>
    </template>
  </Dialog>
</template>
