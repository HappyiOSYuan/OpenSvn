import { ref, watch } from "vue";
import { useRouter } from "vue-router";
import { serverHookLocate } from "../api/server";
import type { HookFault } from "../api/types";
import { useHooksStore } from "../stores/hooks";
import { useServerStore } from "../stores/server";

/**
 * 「去修这个钩子」：只有坏掉的脚本所在的仓库是本机节点上的，`repo` 才有值；`go` 打开它的钩子页并选中脚本。
 */
export function useFixHook(source: () => { url: string; fault: HookFault } | null) {
  const router = useRouter();
  const repo = ref<string | null>(null);
  let seq = 0;
  watch(
    () => {
      const s = source();
      return s ? `${s.url}\n${s.fault.path}` : "";
    },
    async (key) => {
      const my = ++seq;
      repo.value = null;
      const s = source();
      if (!key || !s) return;
      const found = await serverHookLocate(s.url, s.fault.path).catch(() => null);
      if (my === seq) repo.value = found;
    },
    { immediate: true },
  );
  async function go() {
    const s = source();
    const name = repo.value;
    if (!s || !name) return;
    useHooksStore().want({ repo: name, file: s.fault.script });
    useServerStore().tab = "hook";
    await router.push(`/server/local/repo/${encodeURIComponent(name)}`);
  }
  return { repo, go };
}
