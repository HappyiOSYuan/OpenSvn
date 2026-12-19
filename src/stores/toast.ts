import { defineStore } from "pinia";
import { usePodStore } from "./pod";

/**
 * 旧的 toast 接口，现在把消息转给状态舱显示（消息形态，handoff 3.2）：
 * 成功 / 信息 4 秒后回到空闲；失败要用户看到，不自动消失，带 x。
 * 调用方不用改。要带按钮、进度或撤销的，直接用 usePodStore()。
 */
export const useToastStore = defineStore("toast", () => {
  const pod = usePodStore();

  function push(tone: "ok" | "err" | "info", text: string, ttl?: number) {
    pod.result({ tone, title: text, wcPath: null, persistent: tone === "err", ttl: tone === "err" ? undefined : (ttl ?? 4000) });
  }
  return {
    dismiss: (id: string) => pod.clear(id),
    success: (t: string, ms?: number) => push("ok", t, ms),
    error: (t: string) => push("err", t),
    info: (t: string) => push("info", t),
  };
});
