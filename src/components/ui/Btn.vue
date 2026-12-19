<script setup lang="ts">
import { LoaderCircle } from "lucide-vue-next";
import { computed, ref } from "vue";

/**
 * 按钮（handoff 3.6）。variant：
 *   primary（= pri）主；ton 色调；out（default）描边；red（= danger）危险；red-soft 浅红；warn-o 琥珀描边；
 *   glass 玻璃（顶栏）；link 主色字；ghost 无描边。
 * size：md 30 / sm 26 / xs 24 / big 38（lg 是 big 的旧名）。
 * 悬停状态层、按下 scale .97、按下时从指针处一圈涟漪（减弱动态效果时不出）。
 */
const props = withDefaults(
  defineProps<{
    variant?: "default" | "primary" | "ghost" | "danger" | "pri" | "ton" | "out" | "red" | "red-soft" | "warn-o" | "glass" | "link";
    size?: "md" | "lg" | "xs" | "sm" | "big";
    icon?: boolean;
    loading?: boolean;
    disabled?: boolean;
    /** Faded-out disabled look (opacity) used while a page is loading or busy. */
    dim?: boolean;
    /** Glass button in its pressed / open state. */
    on?: boolean;
    type?: "button" | "submit";
  }>(),
  { variant: "default", size: "md", type: "button" },
);

const VARIANT_CLASS: Record<string, string> = {
  default: "",
  out: "out",
  primary: "pri",
  pri: "pri",
  danger: "red",
  red: "red",
  ton: "ton",
  "red-soft": "red-soft",
  "warn-o": "warn-o",
  glass: "gbtn",
  link: "lk",
  ghost: "ghost",
};
const classes = computed(() => [
  "btn",
  VARIANT_CLASS[props.variant],
  props.size !== "md" && (props.size === "lg" ? "big" : props.size),
  { ic: props.icon, loading: props.loading, disabled: props.disabled && !props.dim, dis: props.dim && props.disabled, on: props.on },
]);

const el = ref<HTMLButtonElement | null>(null);
function ripple(e: PointerEvent) {
  const b = el.value;
  if (!b || document.documentElement.classList.contains("rm") || props.disabled || props.loading) return;
  const r = b.getBoundingClientRect();
  const s = Math.max(r.width, r.height) * 2.2;
  const sp = document.createElement("span");
  sp.className = "ripple";
  sp.style.cssText = `width:${s}px;height:${s}px;left:${e.clientX - r.left - s / 2}px;top:${e.clientY - r.top - s / 2}px`;
  b.appendChild(sp);
  window.setTimeout(() => sp.remove(), 320);
}
</script>

<template>
  <button ref="el" :class="classes" :type="type" :disabled="disabled || loading" :aria-busy="loading || undefined" @pointerdown="ripple">
    <LoaderCircle v-if="loading" class="ic sm spin" aria-hidden="true" />
    <slot />
  </button>
</template>
