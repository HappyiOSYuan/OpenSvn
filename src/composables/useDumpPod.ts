// Export, import and a test run of the server backup show in the status pod while their dialog or
// page is not open.
import { computed, watch, watchEffect } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useDumpStore, type Job } from "../stores/dump";
import { LEVEL, usePodStore, type PodEntry } from "../stores/pod";
import { useScheduleStore } from "../stores/schedule";
import { useServerStore } from "../stores/server";
import { jobPct, jobText } from "../utils/dump";

export function useDumpPod() {
  const pod = usePodStore();
  const sv = useServerStore();
  const dumps = useDumpStore();
  const sched = useScheduleStore();
  const route = useRoute();
  const router = useRouter();

  // Jobs that were already running (after a reload, or started elsewhere).
  watch(
    () => [sv.nodeId, sv.loaded] as const,
    ([node, loaded]) => {
      if (loaded) void dumps.refresh(node);
    },
    { immediate: true },
  );

  const anyDialog = computed(() => !!(dumps.dlg || sched.dlg || sv.dlg));
  const running = computed(() => dumps.jobs.filter((j) => j.running));

  function show(id: string, fields: (Partial<PodEntry> & { title: string }) | null) {
    if (!fields) return pod.clear(id);
    const cur = pod.entries.find((e) => e.id === id);
    // Changed in place, like the repository check: progress must not cover newer results.
    if (cur) Object.assign(cur, fields);
    else pod.add(LEVEL.result, "spin", { id, wcPath: null, ...fields });
  }

  watchEffect(() => {
    const list: Job[] = anyDialog.value ? [] : running.value;
    const j = list[0];
    const rest = list.length - 1;
    show(
      "srv-dump",
      j
        ? {
            title: `${j.cancelling ? "正在取消" : j.op === "dump" ? "正在导出" : "正在导入"} ${j.repo}`,
            sub: `${jobText(j)}${rest ? `，另有 ${rest} 个` : ""}`,
            progress: jobPct(j),
            buttons: [
              { label: "查看", kind: "secondary", run: () => dumps.view(j) },
              { label: "取消", kind: "secondary", run: () => void dumps.cancel(j.node, j.repo), disabled: j.cancelling },
            ],
          }
        : null,
    );

    const hit = Object.entries(sched.nodes).find(([node, s]) => {
      if (!s.run) return false;
      const here = route.name === "server-repo" && route.params.node === node && sv.tab === "bak" && (s.exec ?? (s.status?.installed ? "server" : "client")) === "server";
      return !here;
    });
    const node = hit?.[0];
    const run = hit?.[1].run;
    show(
      "srv-testrun",
      node && run && !anyDialog.value
        ? {
            title: run.cancelling ? "正在取消试跑" : "正在试跑服务器备份",
            sub: run.total ? `${run.done} / ${run.total} 个仓库` : (run.repo ?? undefined),
            progress: run.total ? Math.min(100, Math.floor((run.done / run.total) * 100)) : null,
            buttons: [
              {
                label: "查看",
                kind: "secondary",
                run: () => {
                  sv.tab = "bak";
                  void router.push(`/server/${encodeURIComponent(node)}/repo/${encodeURIComponent(run.from)}`);
                },
              },
              { label: "取消", kind: "secondary", run: () => void sched.cancel(node), disabled: run.cancelling },
            ],
          }
        : null,
    );
    document.documentElement.classList.toggle("has-dpod", running.value.length > 0 || Object.values(sched.nodes).some((s) => s.run));
  });
}
