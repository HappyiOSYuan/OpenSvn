<script setup lang="ts">
import { Check, ChevronDown } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { closeContextMenu, contextMenu } from "../../composables/useContextMenu";
import { useMoreBelow } from "../../composables/useMoreBelow";
import { getLang } from "../../i18n";

const root = ref<HTMLElement | null>(null);
const pos = ref({ x: 0, y: 0 });
const { more, measure } = useMoreBelow(root);
/** Scrolling the page moves what the menu belongs to and closes it; scrolling the menu itself does not. */
function onScroll(e: Event) {
  if (e.target !== root.value) closeContextMenu();
}
function onResize() {
  closeContextMenu();
}

// Keep the menu inside the window: measured after it renders.
watch(
  () => contextMenu.open,
  async (open) => {
    if (open) {
      pos.value = { x: contextMenu.x, y: contextMenu.y };
      document.addEventListener("mousedown", onDoc, true);
      document.addEventListener("keydown", onKey, true);
      document.addEventListener("scroll", onScroll, true);
      window.addEventListener("resize", onResize);
      window.addEventListener("blur", closeContextMenu);
      await nextTick();
      if (clamp()) {
        root.value!.scrollTop = 0;
        measure();
      }
    } else {
      unlisten();
    }
  },
);
/** From the original anchor, so a longer text after a language change still fits in the window. */
function clamp(): boolean {
  const el = root.value;
  if (!el) return false;
  // Not getBoundingClientRect: the entering menu is still scaled down.
  pos.value = {
    x: Math.max(4, Math.min(contextMenu.x, window.innerWidth - el.offsetWidth - 4)),
    y: Math.max(4, Math.min(contextMenu.y, window.innerHeight - el.offsetHeight - 4)),
  };
  return true;
}
watch(
  () => getLang(),
  async () => {
    if (!contextMenu.open) return;
    await nextTick();
    if (contextMenu.open && clamp()) measure();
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
  document.removeEventListener("scroll", onScroll, true);
  window.removeEventListener("resize", onResize);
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
    <div v-if="contextMenu.open" ref="root" class="menu-pop ctx-menu cm" role="menu" :style="style" @scroll="measure" @contextmenu.prevent>
      <template v-for="(it, i) in contextMenu.items" :key="i">
        <div v-if="it.sepBefore" class="m-sep" />
        <div v-if="it.head" class="m-h">{{ it.label }}</div>
        <button v-else type="button" class="side-menu-item" :class="{ red: it.danger }" :role="it.checked !== undefined ? 'menuitemradio' : 'menuitem'" :aria-checked="it.checked" :disabled="it.disabled" :aria-disabled="it.disabled" @click="!it.disabled && run(i)">
          <component :is="it.icon" v-if="it.icon" class="ic sm" />
          <span v-if="it.sub" class="m-t">{{ it.label }}<span class="m-s">{{ it.sub }}</span></span><template v-else>{{ it.label }}</template>
          <span v-if="it.checked !== undefined" class="menu-check"><Check v-if="it.checked" class="ic sm" /></span>
        </button>
      </template>
      <div v-if="more" class="cm-more" aria-hidden="true"><ChevronDown class="ic sm" /></div>
    </div>
  </Transition>
</template>
