import { computed, onBeforeUnmount, onMounted, ref, type Ref } from "vue";

/**
 * Windowing for long lists with known row heights: only rows inside the scroll viewport
 * (plus a small overscan) are rendered. `heights` may change; offsets are recomputed.
 */
export function useVirtualRows(heights: Ref<number[]>, scroller: Ref<HTMLElement | null>, overscan = 8) {
  const scrollTop = ref(0);
  const viewport = ref(600);

  const offsets = computed(() => {
    const out = new Array<number>(heights.value.length + 1);
    let y = 0;
    for (let i = 0; i < heights.value.length; i++) {
      out[i] = y;
      y += heights.value[i];
    }
    out[heights.value.length] = y;
    return out;
  });
  const total = computed(() => offsets.value[offsets.value.length - 1] ?? 0);

  function indexAt(y: number): number {
    const o = offsets.value;
    let lo = 0;
    let hi = o.length - 2;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (o[mid] <= y) lo = mid;
      else hi = mid - 1;
    }
    return Math.max(0, lo);
  }

  const range = computed(() => {
    const n = heights.value.length;
    if (n === 0) return { start: 0, end: 0, top: 0 };
    const start = Math.max(0, indexAt(scrollTop.value) - overscan);
    const end = Math.min(n, indexAt(scrollTop.value + viewport.value) + 1 + overscan);
    return { start, end, top: offsets.value[start] };
  });

  function measure() {
    const el = scroller.value;
    if (!el) return;
    scrollTop.value = el.scrollTop;
    viewport.value = el.clientHeight || viewport.value;
  }
  let ro: ResizeObserver | null = null;
  onMounted(() => {
    measure();
    if (scroller.value && typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(measure);
      ro.observe(scroller.value);
    }
  });
  onBeforeUnmount(() => ro?.disconnect());

  function scrollIntoView(index: number) {
    const el = scroller.value;
    if (!el || index < 0 || index >= heights.value.length) return;
    const top = offsets.value[index];
    const bottom = top + heights.value[index];
    if (top < el.scrollTop) el.scrollTop = top;
    else if (bottom > el.scrollTop + el.clientHeight) el.scrollTop = bottom - el.clientHeight;
  }

  return { range, total, onScroll: measure, scrollIntoView, offsets };
}
