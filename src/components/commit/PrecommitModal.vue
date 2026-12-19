<script setup lang="ts">
import { X } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref, watch } from "vue";

/**
 * Shell of the pre-commit dialogs: header with icon / title / subtitle, scrolling body, footer.
 * Focus is trapped inside; initial focus goes to the safe button marked data-autofocus (never a
 * button that submits), Esc and the backdrop emit `close`. Focus is handed back by the caller.
 */
const props = defineProps<{
  open: boolean;
  title: string;
  sub?: string;
  tone: "warn" | "err";
  width: number;
  /** Max height of the scrolling body; the rest is not clipped. */
  bodyMax?: number;
  narrow?: boolean;
  /** Show the x button. */
  closable?: boolean;
}>();
const emit = defineEmits<{ close: [] }>();

const card = ref<HTMLElement | null>(null);

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    emit("close");
    return;
  }
  if (e.key !== "Tab") return;
  const items = card.value ? Array.from(card.value.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => !el.closest("[inert]")) : [];
  if (!items.length) {
    e.preventDefault();
    return;
  }
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement as HTMLElement | null;
  const outside = !card.value?.contains(active);
  if (e.shiftKey && (active === first || outside)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (active === last || outside)) {
    e.preventDefault();
    first.focus();
  }
}

/** Put focus back on the safe button (for example after the focused card disappeared). */
function focusSafe() {
  const t = card.value?.querySelector<HTMLElement>("[data-autofocus]") ?? card.value;
  t?.focus();
}
defineExpose({ focusSafe });

watch(
  () => props.open,
  async (open) => {
    if (open) {
      document.addEventListener("keydown", onKey, true);
      await nextTick();
      focusSafe();
    } else document.removeEventListener("keydown", onKey, true);
  },
  { immediate: true },
);
onBeforeUnmount(() => document.removeEventListener("keydown", onKey, true));
</script>

<template>
  <Teleport to="body">
    <Transition name="pkm" appear>
      <div v-if="open" class="pk-mask" @mousedown.self="emit('close')">
        <div
          ref="card"
          :class="['pk-modal', { narrow }]"
          :style="{ width: width + 'px' }"
          role="alertdialog"
          aria-modal="true"
          :aria-label="title"
          tabindex="-1"
        >
          <div class="pk-mh">
            <div :class="['pk-mh-ic', tone]"><slot name="icon" /></div>
            <div class="pk-mh-text">
              <div class="pk-title">{{ title }}</div>
              <div v-if="sub" class="pk-sub">{{ sub }}</div>
            </div>
            <button v-if="closable" type="button" class="pk-close" aria-label="关闭" @click="emit('close')"><X class="ic sm" /></button>
          </div>
          <div class="pk-body" :style="bodyMax ? { maxHeight: bodyMax + 'px' } : undefined"><slot /></div>
          <div class="pk-mf"><slot name="footer" /></div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
