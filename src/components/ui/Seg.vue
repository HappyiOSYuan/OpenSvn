<script setup lang="ts" generic="T extends string">
import { nextTick, onBeforeUnmount, onMounted, ref, watch, type Component } from "vue";

/** 分段控件（handoff 3.7）：滑块在选项间 240ms 弹簧滑动。 */
const props = defineProps<{ options: { value: T; label: string; icon?: Component; disabled?: boolean; title?: string }[]; modelValue: T }>();
defineEmits<{ "update:modelValue": [value: T] }>();

const root = ref<HTMLElement | null>(null);
const knob = ref({ left: 0, width: 0 });
const ready = ref(false);
let ro: ResizeObserver | null = null;

function place() {
  const on = root.value?.querySelector<HTMLElement>("button.on");
  if (!on) {
    ready.value = false;
    return;
  }
  knob.value = { left: on.offsetLeft, width: on.offsetWidth };
  ready.value = true;
}
onMounted(async () => {
  await nextTick();
  place();
  if (root.value && typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(place);
    ro.observe(root.value);
  }
});
onBeforeUnmount(() => ro?.disconnect());
watch(() => [props.modelValue, props.options], async () => {
  await nextTick();
  place();
}, { deep: true });
</script>

<template>
  <span ref="root" :class="['seg', { ready }]" role="group">
    <span class="knob" :style="{ left: knob.left + 'px', width: knob.width + 'px' }" />
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      :class="{ on: o.value === modelValue }"
      :aria-pressed="o.value === modelValue"
      :disabled="o.disabled"
      :title="o.title"
      @click="$emit('update:modelValue', o.value)"
    >
      <component :is="o.icon" v-if="o.icon" class="ic" />{{ o.label }}
    </button>
  </span>
</template>
