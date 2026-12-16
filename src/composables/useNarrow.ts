import { onBeforeUnmount, ref } from "vue";

/** True below 1100px: the sidebar is an icon rail and pages use their compact layout. */
export function useNarrow() {
  const mq = window.matchMedia("(max-width: 1099px)");
  const narrow = ref(mq.matches);
  const on = () => (narrow.value = mq.matches);
  mq.addEventListener("change", on);
  onBeforeUnmount(() => mq.removeEventListener("change", on));
  return narrow;
}
