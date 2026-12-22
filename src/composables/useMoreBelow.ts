import { ref, type Ref } from "vue";

/** Whether a scrolling menu has items hidden below; call `measure` after it renders and on its scroll. */
export function useMoreBelow(el: Ref<HTMLElement | null>) {
  const more = ref(false);
  function measure() {
    const e = el.value;
    more.value = !!e && e.scrollHeight - e.scrollTop - e.clientHeight > 4;
  }
  return { more, measure };
}
