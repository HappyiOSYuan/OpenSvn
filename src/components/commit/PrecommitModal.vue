<script setup lang="ts">
import { t } from "../../i18n";
import { X } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { usePodStore } from "../../stores/pod";
import Btn from "../ui/Btn.vue";
import { focusTopDialog, useDialogLayer } from "../ui/dialogStack";
import { originOffset } from "../ui/pointer";

/**
 * Shell of the pre-commit dialogs: header with icon / title / subtitle, scrolling body, footer.
 * Focus is trapped inside; initial focus goes to the safe button marked data-autofocus (never a
 * button that submits), Esc and the backdrop emit `close`. Focus is handed back by the caller.
 */
const props = defineProps<{
  open: boolean;
  title: string;
  sub?: string;
  tone: "warn" | "err" | "info";
  width: number;
  /** Extra class on the card (the merge panel adds one for its leave animation). */
  cardClass?: string;
  /** Max height of the scrolling body; the rest is not clipped. */
  bodyMax?: number;
  narrow?: boolean;
  /** Show the x button. */
  closable?: boolean;
}>();
const emit = defineEmits<{ close: [] }>();

const card = ref<HTMLElement | null>(null);
const pod = usePodStore();
const origin = ref<Record<string, string>>({});
let counted = false;
const layer = useDialogLayer(() => card.value);
const z = layer.z;
const under = layer.under;

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function onKey(e: KeyboardEvent) {
  if (!layer.isTop()) return;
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
      origin.value = originOffset();
      layer.open();
      document.addEventListener("keydown", onKey, true);
      if (!counted) {
        counted = true;
        pod.pushOverlay();
      }
      await nextTick();
      if (layer.isTop()) focusSafe();
    } else {
      document.removeEventListener("keydown", onKey, true);
      if (counted) {
        counted = false;
        pod.popOverlay();
      }
      if (layer.close()) focusTopDialog();
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKey, true);
  if (layer.close()) focusTopDialog();
  if (counted) {
    counted = false;
    pod.popOverlay();
  }
});
</script>

<template>
  <Teleport to="body">
    <Transition name="dlg" appear>
      <div v-if="open" class="dlg-root pk-root" :class="{ 'dlg-under': under }" :style="{ zIndex: z }">
        <div class="scrim" />
        <div class="dlg-wrap" @mousedown.self="emit('close')">
          <div
            ref="card"
            :class="['dlg', 'pk-dlg', { narrow }, cardClass]"
            :style="{ width: width + 'px', ...origin }"
            role="alertdialog"
            aria-modal="true"
            :aria-label="title"
            tabindex="-1"
          >
            <div class="pk-mh">
              <div :class="['pk-mh-ic', tone]"><slot name="icon" /></div>
              <div class="pk-mh-text">
                <h2 class="pk-title">{{ title }}</h2>
                <p v-if="sub" class="pk-sub">{{ sub }}</p>
              </div>
              <Btn v-if="closable" class="dlg-x" variant="ghost" size="sm" icon :aria-label="t('关闭')" @click="emit('close')"><X /></Btn>
            </div>
            <div class="pk-body" :style="bodyMax ? { maxHeight: bodyMax + 'px' } : undefined"><slot /></div>
            <div class="pk-mf"><slot name="footer" /></div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
