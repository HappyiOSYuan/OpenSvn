import { defineStore } from "pinia";
import { ref } from "vue";

export interface ToastItem {
  id: number;
  kind: "success" | "error" | "info";
  text: string;
}

export const useToastStore = defineStore("toast", () => {
  const items = ref<ToastItem[]>([]);
  let seq = 0;

  function push(kind: ToastItem["kind"], text: string, ms = 2600) {
    const id = ++seq;
    items.value.push({ id, kind, text });
    window.setTimeout(() => dismiss(id), ms);
  }
  function dismiss(id: number) {
    items.value = items.value.filter((t) => t.id !== id);
  }
  return {
    items,
    dismiss,
    success: (t: string, ms?: number) => push("success", t, ms),
    error: (t: string) => push("error", t, 4200),
    info: (t: string) => push("info", t),
  };
});
