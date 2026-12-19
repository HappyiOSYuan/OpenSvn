<script setup lang="ts">
import { Check } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref, watch, type Component } from "vue";
import { usePodStore } from "../../stores/pod";

export interface PopItem {
  key?: string;
  label?: string;
  sub?: string;
  icon?: Component;
  red?: boolean;
  disabled?: boolean;
  on?: boolean;
  /** `sep` draws a divider, `head` a small title. */
  type?: "sep" | "head";
  /** Small digit hint at the right (the cell menu's 1 / 2 / 3 / 0). */
  hint?: string;
}

/** 弹出菜单（权限格子菜单、更多菜单、备份菜单）：按钮旁边弹出，Esc 或点外面关闭，↑↓ 选择。 */
const props = withDefaults(defineProps<{ items: PopItem[]; width?: number; align?: "left" | "right" }>(), { width: 230, align: "left" });
const emit = defineEmits<{ pick: [key: string]; open: [] }>();

const open = ref(false);
const root = ref<HTMLElement | null>(null);
const menu = ref<HTMLElement | null>(null);
const style = ref<Record<string, string>>({});
const pod = usePodStore();

function place() {
  const r = root.value?.getBoundingClientRect();
  if (!r) return;
  const below = window.innerHeight - r.bottom;
  const est = Math.min(props.items.length * 40 + 20, 340);
  const st: Record<string, string> = { width: `${props.width}px`, position: "fixed" };
  if (below < est + 12 && r.top > est) st.bottom = `${window.innerHeight - r.top + 6}px`;
  else st.top = `${r.bottom + 6}px`;
  if (props.align === "right") st.right = `${Math.max(8, window.innerWidth - r.right)}px`;
  else st.left = `${Math.min(Math.max(8, r.left), window.innerWidth - props.width - 8)}px`;
  style.value = st;
}
function close() {
  open.value = false;
}
function onDoc(e: MouseEvent) {
  const t = e.target as Node;
  if (menu.value?.contains(t) || root.value?.contains(t)) return;
  close();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    close();
    return;
  }
  const btns = Array.from(menu.value?.querySelectorAll<HTMLButtonElement>("button:not([disabled])") ?? []);
  if (!btns.length) return;
  const i = btns.indexOf(document.activeElement as HTMLButtonElement);
  if (e.key === "ArrowDown") {
    e.preventDefault();
    btns[(i + 1) % btns.length].focus();
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    btns[(i - 1 + btns.length) % btns.length].focus();
  } else {
    const hit = props.items.find((x) => x.hint === e.key && !x.disabled);
    if (hit?.key) {
      e.preventDefault();
      pick(hit);
    }
  }
}
function pick(it: PopItem) {
  if (it.disabled || !it.key) return;
  close();
  emit("pick", it.key);
}
async function toggle() {
  if (open.value) return close();
  place();
  open.value = true;
  emit("open");
  await nextTick();
  (menu.value?.querySelector<HTMLButtonElement>("button.on") ?? menu.value?.querySelector<HTMLButtonElement>("button:not([disabled])"))?.focus();
}
watch(open, (o) => {
  if (o) {
    pod.pushOverlay();
    window.setTimeout(() => document.addEventListener("mousedown", onDoc), 0);
    document.addEventListener("keydown", onKey, true);
  } else {
    pod.popOverlay();
    document.removeEventListener("mousedown", onDoc);
    document.removeEventListener("keydown", onKey, true);
  }
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDoc);
  document.removeEventListener("keydown", onKey, true);
  if (open.value) pod.popOverlay();
});
defineExpose({ toggle, close });
</script>

<template>
  <span ref="root" class="menu-btn">
    <slot :toggle="toggle" :open="open" />
    <Teleport to="body">
      <Transition name="pop">
        <div v-if="open" ref="menu" class="menu-pop" :style="style" role="menu">
          <template v-for="(it, i) in items" :key="i">
            <div v-if="it.type === 'sep'" class="m-sep" />
            <div v-else-if="it.type === 'head'" class="pop-h">{{ it.label }}</div>
            <button v-else type="button" role="menuitem" :class="['side-menu-item', { red: it.red, on: it.on }]" :disabled="it.disabled" @click="pick(it)">
              <component :is="it.icon" v-if="it.icon" class="ic" />
              <span class="m-t"><span>{{ it.label }}</span><span v-if="it.sub" class="m-s">{{ it.sub }}</span></span>
              <span v-if="it.on" class="menu-check"><Check class="ic sm" /></span>
              <span v-else-if="it.hint" class="m-s mono">{{ it.hint }}</span>
            </button>
          </template>
        </div>
      </Transition>
    </Teleport>
  </span>
</template>
