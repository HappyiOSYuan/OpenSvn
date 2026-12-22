// A running check shows in the status pod while the page that has its progress bar is not open.
import { computed, watchEffect } from "vue";
import { useRoute, useRouter } from "vue-router";
import { LEVEL, usePodStore } from "../stores/pod";
import { useServerStore } from "../stores/server";
import { useVerifyStore, type Check } from "../stores/verify";
import { checkPct, checkText } from "../utils/verify";

const ID = "srv-verify";

export function useVerifyPod() {
  const pod = usePodStore();
  const sv = useServerStore();
  const verify = useVerifyStore();
  const route = useRoute();
  const router = useRouter();

  function onScreen(c: Check): boolean {
    if (String(route.params.node ?? "") !== c.node) return false;
    if (c.id === null) return route.name === "server-verify" || (route.name === "server-repo" && route.params.name === c.repo && sv.tab === "info");
    return route.name === "server-repo" && route.params.name === c.repo && sv.tab === "bak";
  }
  function view(c: Check) {
    const node = encodeURIComponent(c.node);
    if (c.id === null) return void router.push(`/server/${node}/verify`);
    sv.tab = "bak";
    void router.push(`/server/${node}/repo/${encodeURIComponent(c.repo)}`);
  }
  const hidden = computed(() => verify.running.filter((c) => !onScreen(c)));

  watchEffect(() => {
    const c = hidden.value[0];
    document.documentElement.classList.toggle("has-vpod", !!c);
    if (!c) return pod.clear(ID);
    const rest = hidden.value.length - 1;
    const fields = {
      title: `${c.cancelling ? "正在取消检查" : "正在检查"} ${c.id === null ? c.repo : `${c.repo} 的备份`}`,
      sub: `${checkText(c)}${rest ? `，另有 ${rest} 个` : ""}`,
      progress: checkPct(c),
      buttons: [
        { label: "查看", kind: "secondary" as const, run: () => view(c) },
        { label: "取消", kind: "secondary" as const, run: () => void verify.cancel(c.node, c.repo), disabled: c.cancelling },
      ],
    };
    const cur = pod.entries.find((e) => e.id === ID);
    // Changed in place: adding it again would put it above newer results every time the progress moves.
    if (cur) Object.assign(cur, fields);
    // The lowest level: a check can take hours and must not cover results, undo or unsaved changes.
    else pod.add(LEVEL.result, "spin", { id: ID, wcPath: null, ...fields });
  });
}
