<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { highlight } from "../../diff/syntax";

/** A textarea over its highlighted copy, with a fixed line number column: all three 12px / 21px. */
const props = defineProps<{ modelValue: string; readonly?: boolean; errorLines: number[]; jump: { line: number; n: number } | null; label: string }>();
const emit = defineEmits<{ "update:modelValue": [v: string]; save: [] }>();

const cache = new Map<string, { t: string; k?: string }[]>();
function segments(line: string) {
  let out = cache.get(line);
  if (!out) {
    out = [];
    let at = 0;
    for (const r of highlight(line, "hash")) {
      if (r.s > at) out.push({ t: line.slice(at, r.s) });
      out.push({ t: line.slice(r.s, r.e), k: r.k });
      at = r.e;
    }
    if (at < line.length) out.push({ t: line.slice(at) });
    if (cache.size > 5000) cache.clear();
    cache.set(line, out);
  }
  return out;
}
const lines = computed(() => props.modelValue.split("\n"));
const bad = computed(() => new Set(props.errorLines));

const ta = ref<HTMLTextAreaElement | null>(null);
const pos = ref({ x: 0, y: 0 });
const sync = () => ta.value && (pos.value = { x: ta.value.scrollLeft, y: ta.value.scrollTop });

/** Caret to the end of the line; only the editor scrolls. */
async function go(line: number) {
  await nextTick();
  const el = ta.value;
  if (!el) return;
  const at = lines.value.slice(0, line).join("\n").length;
  el.focus({ preventScroll: true });
  el.setSelectionRange(at, at);
  el.scrollTop = Math.max(0, (line - 1) * 21 - el.clientHeight / 2);
  el.scrollLeft = 0;
  sync();
}
watch(() => props.jump?.n, () => props.jump && void go(props.jump.line));
onMounted(() => props.jump && void go(props.jump.line));

function onKey(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    emit("save");
  }
}
</script>

<template>
  <div class="hk-code">
    <div class="hk-gutter" aria-hidden="true">
      <div :style="{ transform: `translateY(${-pos.y}px)` }">
        <div v-for="(_, i) in lines" :key="i" :class="['hk-ln-n', { err: bad.has(i + 1) }]">{{ i + 1 }}</div>
      </div>
    </div>
    <div class="hk-edit">
      <div class="hk-hl" aria-hidden="true">
        <div class="hk-hl-in" :style="{ transform: `translate(${-pos.x}px, ${-pos.y}px)` }">
          <div v-for="(l, i) in lines" :key="i" :class="['hk-ln', { err: bad.has(i + 1) }]"><span v-for="(s, j) in segments(l)" :key="j" :class="s.k ? `hk-syn-${s.k}` : undefined">{{ s.t }}</span></div>
        </div>
      </div>
      <textarea
        ref="ta"
        class="hk-ta"
        wrap="off"
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        :aria-label="label"
        :readonly="readonly"
        :value="modelValue"
        @input="emit('update:modelValue', ($event.target as HTMLTextAreaElement).value)"
        @scroll="sync"
        @keydown="onKey"
      />
    </div>
  </div>
</template>
