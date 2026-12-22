<script setup lang="ts">
import { t } from "../../i18n";
import { computed } from "vue";
import type { DiffFile } from "../../api/types";

/** 预告里一边的差异：每个块一行块头，后面是带行号的行。太长的只给前面一部分。 */
const props = defineProps<{ diff: DiffFile | null; empty?: string }>();
const MAX = 400;
type Row = { t: "hunk"; text: string } | { t: "line"; kind: string; no: number | null; text: string };
const rows = computed(() => {
  const list: Row[] = [];
  let n = 0;
  for (const h of props.diff?.hunks ?? []) {
    const end = Math.max(h.new_start, h.new_start + h.new_len - 1);
    list.push({ t: "hunk", text: !h.new_len ? t("第 {line} 行之后", { line: h.old_start }) : end > h.new_start ? t("第 {from}–{to} 行", { from: h.new_start, to: end }) : t("第 {line} 行", { line: h.new_start }) });
    for (const l of h.lines) {
      if (n++ >= MAX) return { list, cut: true };
      list.push({ t: "line", kind: l.kind, no: l.kind === "del" ? l.old_no : l.new_no, text: l.text });
    }
  }
  return { list, cut: false };
});
</script>

<template>
  <div class="upf-lines">
    <template v-for="(r, i) in rows.list" :key="i">
      <div v-if="r.t === 'hunk'" class="upf-hk">{{ r.text }}</div>
      <div v-else :class="['upf-ln', r.kind]"><span class="g">{{ r.no ?? "" }}</span><span class="s">{{ r.kind === "add" ? "+" : r.kind === "del" ? "−" : "" }}</span><span class="c">{{ r.text || " " }}</span></div>
    </template>
    <div v-if="rows.cut" class="upf-hk">{{ t('只显示前 {MAX} 行', { MAX }) }}</div>
    <div v-if="!rows.list.length" class="upf-none-d">{{ empty || (diff?.binary ? t("二进制文件，没有文字差异") : diff?.too_large ? t("文件太大，没有显示差异") : t("没有文字上的改动")) }}</div>
  </div>
</template>
