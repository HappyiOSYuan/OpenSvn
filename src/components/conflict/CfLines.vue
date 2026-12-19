<script setup lang="ts">
import { computed } from "vue";
import { langOf, segments } from "../diff/syntax";

/** 带行号和语法着色的代码行（冲突块用）。`lines` 为空且给了 `empty` 时画一行灰字说明。 */
const props = defineProps<{
  lines: string[];
  /** 第一行的行号。 */
  start: number;
  /** 用来判断语言的文件路径。 */
  file: string;
  /** 行号固定写这个值（上下文行只显示一个行号时用）。 */
  fixedNo?: number;
  dim?: boolean;
  /** 没有内容时显示的说明。 */
  empty?: string;
  /** 行号格宽度之外的额外 class。 */
  lock?: boolean;
}>();
const lang = computed(() => langOf(props.file));
const rows = computed(() => props.lines.map((t, k) => ({ no: props.fixedNo ?? props.start + k, segs: segments(t, lang.value) })));
</script>

<template>
  <div v-for="(r, k) in rows" :key="k" :class="['cf-ln', { dim, lock }]">
    <span class="g">{{ r.no }}</span><span class="c"><template v-for="(s, j) in r.segs" :key="j"><span v-if="s.k" :class="`syn-${s.k}`">{{ s.t }}</span><template v-else>{{ s.t }}</template></template>{{ " " }}</span>
  </div>
  <div v-if="!lines.length && empty" class="cf-ln empty"><span class="g" /><span class="c">{{ empty }}</span></div>
</template>
