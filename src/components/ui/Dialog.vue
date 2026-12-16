<script setup lang="ts">
import { X } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref, watch } from "vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    size?: "md" | "sm" | "lg";
    /** Show the x button and allow Esc. */
    closable?: boolean;
    /** Clicking the dimmed backdrop closes the dialog. */
    backdropClose?: boolean;
    /** Footer buttons: first group left, rest right. */
    split?: boolean;
  }>(),
  { size: "md", closable: true, backdropClose: true },
);
const emit = defineEmits<{ close: [] }>();

const modal = ref<HTMLElement | null>(null);
let lastFocus: HTMLElement | null = null;

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function focusables(): HTMLElement[] {
  return modal.value ? Array.from(modal.value.querySelectorAll<HTMLElement>(FOCUSABLE)) : [];
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && props.closable) {
    e.stopPropagation();
    emit("close");
    return;
  }
  if (e.key !== "Tab") return;
  const items = focusables();
  if (!items.length) {
    e.preventDefault();
    return;
  }
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement as HTMLElement | null;
  if (e.shiftKey && (active === first || !modal.value?.contains(active))) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (active === last || !modal.value?.contains(active))) {
    e.preventDefault();
    first.focus();
  }
}

watch(
  () => props.open,
  async (open) => {
    if (open) {
      lastFocus = document.activeElement as HTMLElement | null;
      document.addEventListener("keydown", onKey, true);
      await nextTick();
      // Inputs get focus; dialogs without one (confirmations) focus the card so no button looks pre-pressed.
      const target = modal.value?.querySelector<HTMLElement>("[data-autofocus]") ?? modal.value?.querySelector<HTMLElement>("input:not([disabled])") ?? modal.value;
      target?.focus();
    } else {
      document.removeEventListener("keydown", onKey, true);
      lastFocus?.focus?.();
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => document.removeEventListener("keydown", onKey, true));

function onBackdrop() {
  if (props.backdropClose && props.closable) emit("close");
}
</script>

<template>
  <Teleport to="body">
    <Transition name="dlg" appear>
      <div v-if="open" class="backdrop" @mousedown.self="onBackdrop">
        <div
          ref="modal"
          :class="['modal', size !== 'md' && size]"
          role="dialog"
          aria-modal="true"
          :aria-label="title"
          tabindex="-1"
        >
          <div class="modal-h">
            <div class="modal-title"><slot name="icon" /><span>{{ title }}</span></div>
            <button v-if="closable" type="button" class="modal-close" aria-label="关闭" @click="emit('close')">
              <X class="ic sm" />
            </button>
          </div>
          <div class="modal-b"><slot /></div>
          <div v-if="$slots.footer" :class="['modal-f', { split }]"><slot name="footer" /></div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
