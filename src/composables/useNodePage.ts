// Entering a node-level server page (accounts, checks): make the route's node current, then load.
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useServerStore } from "../stores/server";

export function useNodePage(load: (node: string) => void) {
  const sv = useServerStore();
  const route = useRoute();
  const router = useRouter();
  const name = String(route.name);
  const nodeParam = computed(() => String(route.params.node ?? ""));
  async function enter() {
    const id = nodeParam.value;
    if (route.name !== name || !id) return;
    await sv.useNode(id);
    if (route.name !== name || nodeParam.value !== id) return;
    if (sv.isRemote && sv.nodeConn === "down") return;
    // No such node, or nothing to manage yet (tools missing, first setup): the overview says why.
    if (sv.nodeId !== id || !sv.canManageRepos) {
      void router.replace(`/server/${encodeURIComponent(sv.nodeId)}`);
      return;
    }
    load(id);
  }
  const onFocus = () => {
    if (sv.loaded && sv.canManageRepos && sv.nodeId === nodeParam.value) load(sv.nodeId);
  };
  onMounted(() => {
    void enter();
    window.addEventListener("focus", onFocus);
  });
  onBeforeUnmount(() => window.removeEventListener("focus", onFocus));
  watch(nodeParam, () => void enter());
}
