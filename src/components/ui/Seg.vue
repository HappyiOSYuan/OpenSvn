<script setup lang="ts" generic="T extends string">
import { nextTick, onMounted, ref, watch, type Component } from "vue";
import { useSegSizes } from "../../composables/useSegSizes";

/** 分段控件（handoff 3.7）：滑块在选项间 240ms 弹簧滑动。 */
const props = defineProps<{ options: { value: T; label: string; icon?: Component; disabled?: boolean; title?: string }[] }>();
const model = defineModel<T>({ required: true });

const root = ref<HTMLElement | null>(null);
const knob = ref({ left: 0, width: 0 });
const ready = ref(false);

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
});
useSegSizes(root, place);
watch(() => [model.value, props.options], async () => {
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
      :class="{ on: o.value === model }"
      :aria-pressed="o.value === model"
      :disabled="o.disabled"
      :title="o.title"
      @click="model = o.value"
    >
      <component :is="o.icon" v-if="o.icon" class="ic" />{{ o.label }}
    </button>
  </span>
</template>
