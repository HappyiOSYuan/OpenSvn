<script setup lang="ts">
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
    list.push({ t: "hunk", text: h.new_len ? `第 ${h.new_start}${end > h.new_start ? `–${end}` : ""} 行` : `第 ${h.old_start} 行之后` });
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
    <div v-if="rows.cut" class="upf-hk">只显示前 {{ MAX }} 行</div>
    <div v-if="!rows.list.length" class="upf-none-d">{{ empty || (diff?.binary ? "二进制文件，没有文字差异" : diff?.too_large ? "文件太大，没有显示差异" : "没有文字上的改动") }}</div>
  </div>
</template>
