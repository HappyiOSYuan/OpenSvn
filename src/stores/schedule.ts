// The scheduled backup that lives on an SSH node: status, the edited plan and a test run per node.
// The run RPC only returns when it is over, so it lives here and survives leaving the page.
import { defineStore } from "pinia";
import { ref } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { CommandError, SchedulePlan, ScheduleStatus } from "../api/types";
import { usePodStore } from "./pod";
import { t } from "../i18n";

export interface TestRun {
  /** The repository page it was started from. */
  from: string;
  /** Being copied right now. */
  repo: string | null;
  done: number;
  /** 0 = unknown: no percentage. */
  total: number;
  cancelling: boolean;
}
export interface NodeSchedule {
  status: ScheduleStatus | null;
  loading: boolean;
  error: CommandError | null;
  /** What the user picked in the switch; null = follows `installed`. */
  exec: "client" | "server" | null;
  /** Edited settings not on the server yet. */
  draft: SchedulePlan | null;
  run: TestRun | null;
  runError: CommandError | null;
}
export type ScheduleDialog = { node: string; kind: "preview" | "log" | "disable" };

const empty = (): NodeSchedule => ({ status: null, loading: false, error: null, exec: null, draft: null, run: null, runError: null });

export const useScheduleStore = defineStore("schedule", () => {
  const pod = usePodStore();
  const nodes = ref<Record<string, NodeSchedule>>({});
  const dlg = ref<ScheduleDialog | null>(null);
  const of = (node: string): NodeSchedule => nodes.value[node] ?? empty();
  function patch(node: string, p: Partial<NodeSchedule>) {
    nodes.value = { ...nodes.value, [node]: { ...of(node), ...p } };
  }

  const seq: Record<string, number> = {};
  async function load(node: string) {
    const n = (seq[node] = (seq[node] ?? 0) + 1);
    patch(node, { loading: true, error: null });
    try {
      const status = await api.scheduleGet(node);
      if (seq[node] === n) patch(node, { status, loading: false });
    } catch (e) {
      if (seq[node] === n) patch(node, { status: null, error: toCommandError(e), loading: false });
    }
  }
  function applied(node: string, status: ScheduleStatus) {
    seq[node] = (seq[node] ?? 0) + 1;
    patch(node, { status, draft: null, error: null, loading: false, runError: null });
  }
  async function save(node: string, plan: SchedulePlan) {
    applied(node, await api.scheduleSave(node, plan));
    pod.result({ id: "srv-sched-save", wcPath: null, title: () => t("服务器定时备份已写入"), ttl: 4000 });
  }
  async function remove(node: string) {
    applied(node, await api.scheduleRemove(node));
    patch(node, { exec: "client" });
    pod.result({ id: "srv-sched-save", wcPath: null, title: () => t("已停用服务器定时备份"), sub: () => t("已有备份没有删除"), ttl: 5000 });
  }

  let listening = false;
  function listen() {
    if (listening) return;
    listening = true;
    void api.onScheduleProgress((p) => {
      const run = of(p.node).run;
      if (!run || p.phase === "done") return;
      patch(p.node, { run: { ...run, repo: p.repo ?? run.repo, done: run.done + (p.phase === "start" ? 0 : 1) } });
    });
  }
  async function start(node: string, from: string, total: number) {
    if (of(node).run) return;
    listen();
    patch(node, { run: { from, repo: null, done: 0, total, cancelling: false }, runError: null });
    const id = `srv-testrun-done:${node}`;
    try {
      const last = await api.scheduleRun(node);
      patch(node, { run: null });
      const bad = last?.repos.filter((r) => !r.ok).length ?? 0;
      if (last?.error || bad) pod.result({ id, wcPath: null, tone: "err", title: () => t("试跑没有全部成功"), sub: last?.error?.split("\n")[0] ?? (() => t("{bad} 个仓库失败", { bad })) });
      else pod.result({ id, wcPath: null, title: () => t("试跑完成"), sub: last ? () => t("{n} 个仓库全部成功", { n: last.repos.length }) : undefined });
    } catch (e) {
      const err = toCommandError(e);
      // Cancelling is what the user asked for, not a failure.
      if (err.kind === "cancelled") {
        patch(node, { run: null });
        pod.result({ id, wcPath: null, title: () => t("已取消试跑") });
      } else {
        patch(node, { run: null, runError: err });
        pod.result({ id, wcPath: null, tone: "err", title: () => t("试跑没有完成"), sub: err.message.split("\n")[0].slice(0, 120) });
      }
    }
    await load(node);
  }
  async function cancel(node: string) {
    const run = of(node).run;
    if (!run || run.cancelling) return;
    patch(node, { run: { ...run, cancelling: true } });
    try {
      await api.scheduleCancel(node);
    } catch (e) {
      const now = of(node).run;
      if (now) patch(node, { run: { ...now, cancelling: false } });
      pod.result({ id: "srv-testrun-cancel", wcPath: null, tone: "err", title: () => t("没能取消试跑"), sub: toCommandError(e).message });
    }
  }

  return { nodes, dlg, of, patch, load, save, remove, start, cancel };
});
