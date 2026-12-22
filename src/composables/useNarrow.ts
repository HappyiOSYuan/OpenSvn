import { onBeforeUnmount, ref } from "vue";

/** True below 1100px: pages use their compact layout and the sidebar is always an icon rail. The rail the user chose on a wide window does not count here. */
export function useNarrow() {
  const mq = window.matchMedia("(max-width: 1099px)");
  const narrow = ref(mq.matches);
  const on = () => (narrow.value = mq.matches);
  mq.addEventListener("change", on);
  onBeforeUnmount(() => mq.removeEventListener("change", on));
  return narrow;
}
