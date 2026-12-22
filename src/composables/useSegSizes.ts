import { onBeforeUnmount, onMounted, onUpdated, type Ref } from "vue";

/**
 * Calls `place` whenever a segmented control or one of its buttons changes size: a new language,
 * a new count or a loaded font moves the sliding knob without any of the chosen value changing.
 */
export function useSegSizes(root: Ref<HTMLElement | null>, place: () => void) {
  let ro: ResizeObserver | null = null;
  const observe = () => {
    ro ??= typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => place());
    if (!ro || !root.value) return;
    // Observing an element twice does nothing, so new buttons are simply added.
    for (const el of [root.value, ...root.value.querySelectorAll("button")]) ro.observe(el);
  };
  onMounted(observe);
  onUpdated(observe);
  onBeforeUnmount(() => ro?.disconnect());
}
