<script setup lang="ts">
import { X } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref, watch, type Component } from "vue";
import { usePodStore } from "../../stores/pod";
import Btn from "./Btn.vue";
import { focusTopDialog, useDialogLayer } from "./dialogStack";
import { originOffset } from "./pointer";
import { t } from "../../i18n";

/**
 * 对话框外壳（handoff 3.9）：圆角 22、玻璃 + 真模糊；40x40 图标块 -> 标题 -> 内容 -> 底部按钮右对齐。
 * 宽度档：440（还原 / 删除 / 加入 / 清理 / 登录）、484（冲突整文件、树冲突、二进制）、520（检出、证书、确认仍要提交）、540（检查未能完成）。
 * 图标块来自 `icon` 属性或 #icon 插槽；`danger` 让它变红。登录和证书这类必须选的对话框用 :backdrop-close="false"。
 */
const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    /** sm 440, md 520, lg 540（旧三档）；要 484 用 width。 */
    size?: "md" | "sm" | "lg";
    width?: 440 | 480 | 484 | 520 | 540 | 600;
    icon?: Component;
    /** 图标块用红底（不可逆操作）。 */
    danger?: boolean;
    /** Show the x button and allow Esc. */
    closable?: boolean;
    /** Clicking the dimmed backdrop closes the dialog. */
    backdropClose?: boolean;
    /** Footer buttons: the first one goes left, the rest right. */
    split?: boolean;
  }>(),
  { size: "md", closable: true, backdropClose: true },
);
const emit = defineEmits<{ close: [] }>();

const modal = ref<HTMLElement | null>(null);
const pod = usePodStore();
let lastFocus: HTMLElement | null = null;
let counted = false;
const origin = ref<Record<string, string>>({});
const layer = useDialogLayer(() => modal.value);
const z = layer.z;
const under = layer.under;

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function focusables(): HTMLElement[] {
  return modal.value ? Array.from(modal.value.querySelectorAll<HTMLElement>(FOCUSABLE)) : [];
}

function onKey(e: KeyboardEvent) {
  if (!layer.isTop()) return;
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
      // 有输入框先聚焦输入框；没有的（确认类）聚焦对话框本身，避免某个按钮看起来被按下。
      const target = modal.value?.querySelector<HTMLElement>("[data-autofocus]") ?? modal.value?.querySelector<HTMLElement>("input:not([disabled])") ?? modal.value;
      target?.focus();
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

function onBackdrop() {
  if (props.backdropClose && props.closable) emit("close");
}
const w = () => props.width ?? (props.size === "sm" ? 440 : props.size === "lg" ? 540 : 520);
</script>

<template>
  <Teleport to="body">
    <Transition name="dlg" appear>
      <div v-if="open" class="dlg-root" :class="{ 'dlg-under': under }" :style="{ zIndex: z }">
        <div class="scrim" />
        <div class="dlg-wrap" @mousedown.self="onBackdrop">
          <div ref="modal" :class="['dlg', `w${w()}`]" :style="origin" role="dialog" aria-modal="true" :aria-label="title" tabindex="-1">
            <Btn v-if="closable" class="dlg-x" variant="ghost" size="sm" icon :aria-label="t('关闭')" @click="emit('close')"><X /></Btn>
            <div class="dlg-b" style="gap: 14px">
              <div v-if="icon || $slots.icon" :class="['dlg-ic', { red: danger }]" style="margin-bottom: 0">
                <component :is="icon" v-if="icon" />
                <slot name="icon" />
              </div>
              <h2 style="margin: 0">{{ title }}</h2>
              <slot />
            </div>
            <div v-if="$slots.footer" :class="['dlg-f', { split }]"><slot name="footer" /></div>
            <div v-else style="height: 12px" />
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
