<script setup lang="ts" generic="T extends string | number">
import { Check } from "lucide-vue-next";
import { onBeforeUnmount, ref, watch, type Component } from "vue";

const props = defineProps<{
  options: { value: T; label: string }[];
  icon: Component;
  /** Value that means "no filter"; any other value shows the active look. */
  neutral: T;
}>();
const model = defineModel<T>({ required: true });

const open = ref(false);
const root = ref<HTMLElement | null>(null);

function label() {
  return props.options.find((o) => o.value === model.value)?.label ?? String(model.value);
}
function onDoc(e: MouseEvent) {
  if (root.value && !root.value.contains(e.target as Node)) open.value = false;
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    open.value = false;
  }
}
watch(open, (o) => {
  if (o) {
    document.addEventListener("mousedown", onDoc, true);
    document.addEventListener("keydown", onKey, true);
  } else {
    document.removeEventListener("mousedown", onDoc, true);
    document.removeEventListener("keydown", onKey, true);
  }
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDoc, true);
  document.removeEventListener("keydown", onKey, true);
});
function pick(v: T) {
  model.value = v;
  open.value = false;
}
</script>

<template>
  <span ref="root" class="menu-btn">
    <button type="button" :class="['chip glass', { on: model !== neutral }]" :aria-expanded="open" aria-haspopup="listbox" @click="open = !open">
      <component :is="icon" class="ic" />{{ label() }}
    </button>
    <Transition name="pop">
      <div v-if="open" class="menu-pop" role="listbox">
        <button v-for="o in options" :key="String(o.value)" type="button" class="side-menu-item" role="option" :aria-selected="o.value === model" @click="pick(o.value)">
          <span class="m-t">{{ o.label }}</span><span class="menu-check"><Check v-if="o.value === model" class="ic sm" /></span>
        </button>
      </div>
    </Transition>
  </span>
</template>
