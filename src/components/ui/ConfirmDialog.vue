<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch, type Component } from "vue";
import { usePodStore } from "../../stores/pod";
import Btn from "./Btn.vue";
import { focusTopDialog, useDialogLayer } from "./dialogStack";
import { originOffset } from "./pointer";
import { t } from "../../i18n";

/** 确认类对话框（440）：红色图标块 + 标题 + 说明 + 可选文件清单（默认插槽）+ 取消 / 危险确认。初始焦点在「取消」。 */
const props = defineProps<{
  open: boolean;
  title: string;
  desc: string;
  icon: Component;
  confirmLabel: string;
  busy?: boolean;
  confirmDisabled?: boolean;
  /** 快照没存好时在左侧多一个红字按钮，例如「不存快照，仍要还原」。 */
  skipLabel?: string;
}>();
const emit = defineEmits<{ confirm: []; close: []; skip: [] }>();

const modal = ref<HTMLElement | null>(null);
const cancel = ref<InstanceType<typeof Btn> | null>(null);
const pod = usePodStore();
const origin = ref<Record<string, string>>({});
let counted = false;
let lastFocus: HTMLElement | null = null;
const layer = useDialogLayer(() => modal.value);
const z = layer.z;
const under = layer.under;

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
function onKey(e: KeyboardEvent) {
  if (!layer.isTop()) return;
  if (e.key === "Escape" && !props.busy) {
    e.stopPropagation();
    emit("close");
    return;
  }
  if (e.key !== "Tab" || !modal.value) return;
  const items = Array.from(modal.value.querySelectorAll<HTMLElement>(FOCUSABLE));
  if (!items.length) return;
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement as HTMLElement | null;
  if (e.shiftKey && (active === first || !modal.value.contains(active))) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (active === last || !modal.value.contains(active))) {
    e.preventDefault();
    first.focus();
  }
}
watch(
  () => props.open,
  async (o) => {
    if (o) {
      origin.value = originOffset();
      lastFocus = document.activeElement as HTMLElement | null;
      layer.open();
      document.addEventListener("keydown", onKey, true);
      if (!counted) {
        counted = true;
        pod.pushOverlay();
      }
      await nextTick();
      if (!layer.isTop()) return;
      (cancel.value?.$el as HTMLElement | undefined)?.focus();
    } else {
      document.removeEventListener("keydown", onKey, true);
      if (counted) {
        counted = false;
        pod.popOverlay();
      }
      if (layer.close()) {
        lastFocus?.focus?.();
        focusTopDialog();
      }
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
      <div v-if="open" class="dlg-root" :class="{ 'dlg-under': under }" :style="{ zIndex: z }">
        <div class="scrim" />
        <div class="dlg-wrap" @mousedown.self="!busy && emit('close')">
          <div ref="modal" class="dlg w440" :style="origin" role="alertdialog" aria-modal="true" :aria-label="title" tabindex="-1">
            <div class="dlg-b">
              <div class="dlg-ic red"><component :is="icon" /></div>
              <h2>{{ title }}</h2>
              <p class="dlg-desc">{{ desc }}</p>
              <div v-if="$slots.default" class="dlg-files"><slot /></div>
              <slot name="note" />
            </div>
            <div :class="['dlg-f', { split: !!skipLabel }]">
              <Btn v-if="skipLabel" variant="ghost" class="red-t" :disabled="busy" @click="emit('skip')">{{ skipLabel }}</Btn>
              <Btn ref="cancel" variant="out" :disabled="busy" @click="emit('close')">{{ t("取消") }}</Btn>
              <Btn variant="red" :loading="busy" :disabled="confirmDisabled" @click="emit('confirm')">{{ confirmLabel }}</Btn>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
