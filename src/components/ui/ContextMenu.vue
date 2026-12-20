<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { closeContextMenu, contextMenu } from "../../composables/useContextMenu";

const root = ref<HTMLElement | null>(null);
const pos = ref({ x: 0, y: 0 });

// Keep the menu inside the window: measured after it renders.
watch(
  () => contextMenu.open,
  async (open) => {
    if (open) {
      pos.value = { x: contextMenu.x, y: contextMenu.y };
      document.addEventListener("mousedown", onDoc, true);
      document.addEventListener("keydown", onKey, true);
      document.addEventListener("scroll", closeContextMenu, true);
      window.addEventListener("blur", closeContextMenu);
      await nextTick();
      const el = root.value;
      if (el) {
        const r = el.getBoundingClientRect();
        pos.value = {
          x: Math.max(4, Math.min(contextMenu.x, window.innerWidth - r.width - 4)),
          y: Math.max(4, Math.min(contextMenu.y, window.innerHeight - r.height - 4)),
        };
      }
    } else {
      unlisten();
    }
  },
);
function onDoc(e: MouseEvent) {
  if (root.value && !root.value.contains(e.target as Node)) closeContextMenu();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    closeContextMenu();
  }
}
function unlisten() {
  document.removeEventListener("mousedown", onDoc, true);
  document.removeEventListener("keydown", onKey, true);
  document.removeEventListener("scroll", closeContextMenu, true);
  window.removeEventListener("blur", closeContextMenu);
}
onBeforeUnmount(unlisten);

const style = computed(() => ({ left: pos.value.x + "px", top: pos.value.y + "px" }));
function run(i: number) {
  const item = contextMenu.items[i];
  closeContextMenu();
  item?.run();
}
</script>

<template>
  <Transition name="pop">
    <div v-if="contextMenu.open" ref="root" class="menu-pop ctx-menu" role="menu" :style="style" @contextmenu.prevent>
      <template v-for="(it, i) in contextMenu.items" :key="it.label">
        <div v-if="it.sepBefore" class="m-sep" />
        <button type="button" class="side-menu-item" role="menuitem" :disabled="it.disabled" :aria-disabled="it.disabled" @click="!it.disabled && run(i)">
          <component :is="it.icon" v-if="it.icon" class="ic sm" />
          <span v-if="it.sub" class="m-t">{{ it.label }}<span class="m-s">{{ it.sub }}</span></span><template v-else>{{ it.label }}</template>
        </button>
      </template>
    </div>
  </Transition>
</template>
