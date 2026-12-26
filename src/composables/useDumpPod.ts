// Export, import and a test run of the server backup show in the status pod while their dialog or
// page is not open.
import { computed, watch, watchEffect } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useDumpStore, type Job } from "../stores/dump";
import { LEVEL, usePodStore, type EntryInput } from "../stores/pod";
import { useScheduleStore } from "../stores/schedule";
import { useServerStore } from "../stores/server";
import { jobPct, jobText } from "../utils/dump";
import { t } from "../i18n";
import { clauses } from "../i18n";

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

  function show(id: string, fields: EntryInput | null) {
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
            title: () => (j.cancelling ? t("正在取消 {repo}", { repo: j.repo }) : j.op === "dump" ? t("正在导出 {repo}", { repo: j.repo }) : t("正在导入 {repo}", { repo: j.repo })),
            sub: () => (rest ? clauses([jobText(j), t("另有 {n} 个", { n: rest })]) : jobText(j)),
            progress: jobPct(j),
            buttons: [
              { label: () => t("查看"), kind: "secondary", run: () => dumps.view(j) },
              { label: () => t("取消"), kind: "secondary", run: () => void dumps.cancel(j.node, j.repo), disabled: j.cancelling },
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
            title: () => (run.cancelling ? t("正在取消试跑") : t("正在试跑服务器备份")),
            sub: run.total ? () => t("{done} / {total} 个仓库", { done: run.done, total: run.total }) : (run.repo ?? undefined),
            progress: run.total ? Math.min(100, Math.floor((run.done / run.total) * 100)) : null,
            buttons: [
              {
                label: () => t("查看"),
                kind: "secondary",
                run: () => {
                  sv.tab = "bak";
                  void router.push(`/server/${encodeURIComponent(node)}/repo/${encodeURIComponent(run.from)}`);
                },
              },
              { label: () => t("取消"), kind: "secondary", run: () => void sched.cancel(node), disabled: run.cancelling },
            ],
          }
        : null,
    );
    document.documentElement.classList.toggle("has-dpod", running.value.length > 0 || Object.values(sched.nodes).some((s) => s.run));
  });
}
