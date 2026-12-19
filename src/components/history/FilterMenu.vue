<script setup lang="ts">
import { Check, ChevronDown } from "lucide-vue-next";
import { onBeforeUnmount, ref, watch, type Component } from "vue";

/** 历史页顶栏的筛选 chip + 菜单（handoff 3.8 / 3.11）：路径、作者、时间共用。 */
export interface FilterItem {
  /** "h" 分组标题、"sep" 分隔线；缺省是普通项。 */
  type?: "h" | "sep";
  value?: string | number;
  label?: string;
  sub?: string;
  icon?: Component;
  mono?: boolean;
  disabled?: boolean;
}
const props = defineProps<{
  icon: Component;
  label: string;
  mono?: boolean;
  active?: boolean;
  items: FilterItem[];
  selected?: string | number | null;
  align?: "left" | "right";
  width?: number;
  title?: string;
  /** 选这一项不关菜单，菜单内容换成 `panel` 插槽（如日期范围）。 */
  panelValue?: string | number;
}>();
const emit = defineEmits<{ pick: [value: string | number] }>();

const open = ref(false);
const panel = ref(false);
const root = ref<HTMLElement | null>(null);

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
  if (!o) panel.value = false;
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
function pick(it: FilterItem) {
  if (it.disabled || it.value === undefined) return;
  emit("pick", it.value);
  if (props.panelValue !== undefined && it.value === props.panelValue) panel.value = true;
  else open.value = false;
}
</script>

<template>
  <span ref="root" class="menu-btn h2-fm">
    <button type="button" :class="['chip glass', { on: active }]" :aria-expanded="open" aria-haspopup="menu" :title="title" @click="open = !open">
      <component :is="icon" class="ic" /><span :class="['h2-fm-l', { mono }]">{{ label }}</span><ChevronDown class="ic h2-fm-c" />
    </button>
    <Transition name="pop">
      <div v-if="open" :class="['menu-pop', align === 'left' && 'left']" :style="{ width: width ? `${width}px` : undefined }" role="menu">
        <slot v-if="panel" name="panel" :close="() => (open = false)" :back="() => (panel = false)" />
        <template v-else>
          <template v-for="(it, i) in items" :key="i">
            <div v-if="it.type === 'h'" class="m-h">{{ it.label }}</div>
            <div v-else-if="it.type === 'sep'" class="m-sep" />
            <button v-else type="button" class="side-menu-item" role="menuitem" :disabled="it.disabled" @click="pick(it)">
              <component :is="it.icon" v-if="it.icon" class="ic" />
              <span class="m-t"><span :class="['h2-fm-t', { mono: it.mono }]">{{ it.label }}</span><span v-if="it.sub" class="m-s">{{ it.sub }}</span></span>
              <span class="menu-check"><Check v-if="it.value !== undefined && it.value === selected" class="ic sm" /></span>
            </button>
          </template>
        </template>
      </div>
    </Transition>
  </span>
</template>
