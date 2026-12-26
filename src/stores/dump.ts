// Repository export and import. The RPCs return only when a job is over, so jobs live here and
// survive leaving the dialog or the page; `dump_status` brings them back after a reload.
import { defineStore } from "pinia";
import { ref } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { CommandError, DumpJob, DumpParams, DumpProgress, DumpResult, LoadParams } from "../api/types";
import { formatBytes } from "../utils/format";
import { usePodStore } from "./pod";
import { useServerStore } from "./server";
import { t } from "../i18n";

export interface Job {
  node: string;
  repo: string;
  op: "dump" | "load";
  path: string;
  place: "local" | "server";
  running: boolean;
  cancelling: boolean;
  /** Seconds since 1970. */
  started: number;
  finished: number | null;
  revision: number;
  /** Export: the first version written. */
  from: number;
  total: number;
  bytes: number;
  totalBytes: number;
  result: DumpResult | null;
  error: CommandError | null;
  /** Started by this window: its RPC is still pending and settles the job. */
  mine: boolean;
  load?: LoadParams;
  dump?: DumpParams;
}
export type DumpDialog = { kind: "export"; node: string; repo: string } | { kind: "import"; node: string; repo?: string };

const now = () => Math.floor(Date.now() / 1000);

export const useDumpStore = defineStore("dump", () => {
  const pod = usePodStore();
  const sv = useServerStore();
  const jobs = ref<Job[]>([]);
  const dlg = ref<DumpDialog | null>(null);
  const jobOf = (node: string, repo: string) => jobs.value.find((j) => j.node === node && j.repo === repo) ?? null;
  const drop = (node: string, repo: string) => (jobs.value = jobs.value.filter((j) => j.node !== node || j.repo !== repo));
  function update(node: string, repo: string, p: Partial<Job>) {
    jobs.value = jobs.value.map((j) => (j.node === node && j.repo === repo ? { ...j, ...p } : j));
  }
  /** Whether the dialog for this job is what the user is looking at. */
  const onScreen = (j: { node: string; repo: string; op: "dump" | "load" }) =>
    dlg.value?.node === j.node && dlg.value.repo === j.repo && dlg.value.kind === (j.op === "dump" ? "export" : "import");

  function view(j: { node: string; repo: string; op: "dump" | "load" }) {
    dlg.value = { kind: j.op === "dump" ? "export" : "import", node: j.node, repo: j.repo };
  }
  /** Closing a dialog forgets a finished job; a running one goes to the status pod. */
  function close() {
    const d = dlg.value;
    dlg.value = null;
    if (d?.repo && jobOf(d.node, d.repo)?.running === false) drop(d.node, d.repo);
  }

  function report(j: Job) {
    if (onScreen(j)) return;
    const id = `srv-dump-done:${j.node}:${j.repo}`;
    const out = j.op === "dump";
    const look = [{ label: () => t("查看"), kind: "secondary" as const, run: () => (view(j), pod.clear(id)) }];
    if (j.error) pod.result({ id, wcPath: null, tone: "err", title: out ? () => t("导出 {repo} 没有完成", { repo: j.repo }) : () => t("导入 {repo} 没有完成", { repo: j.repo }), sub: j.error.message.split("\n")[0].slice(0, 80), buttons: look });
    else pod.result({ id, wcPath: null, title: out ? () => t("已导出 {repo}", { repo: j.repo }) : () => t("已导入 {repo}", { repo: j.repo }), sub: j.op === "dump" && j.result ? formatBytes(j.result.bytes) : undefined, buttons: look, ttl: 8000 });
  }

  function fresh(node: string, repo: string, op: "dump" | "load", path: string, place: "local" | "server", extra: Partial<Job>): Job {
    drop(node, repo);
    const job: Job = { node, repo, op, path, place, running: true, cancelling: false, started: now(), finished: null, revision: 0, from: 0, total: 0, bytes: 0, totalBytes: 0, result: null, error: null, mine: true, ...extra };
    jobs.value = [...jobs.value, job];
    pod.clear(`srv-dump-done:${node}:${repo}`);
    return job;
  }

  async function settle(node: string, repo: string, run: Promise<unknown>) {
    let done: Partial<Job>;
    try {
      const r = await run;
      done = { result: r as DumpResult };
    } catch (e) {
      done = { error: toCommandError(e) };
    }
    const job = jobOf(node, repo);
    if (!job) return;
    // Cancelling is what the user asked for, not a failure.
    if (done.error?.kind === "cancelled") {
      drop(node, repo);
      pod.result({ id: `srv-dump-done:${node}:${repo}`, wcPath: null, title: job.op === "dump" ? () => t("已取消导出 {repo}", { repo }) : () => t("已取消导入 {repo}", { repo }) });
      return;
    }
    update(node, repo, { ...done, running: false, finished: now() });
    if (job.op === "load" && !done.error) {
      // A load answers with the repository; the dialog wants the range.
      update(node, repo, { result: { path: job.path, target: job.place, bytes: job.totalBytes, revision_from: 0, revision_to: (done.result as { youngest?: number | null }).youngest ?? job.revision, warnings: [] } });
      if (sv.nodeId === node) void sv.refreshRepos();
    }
    report(jobOf(node, repo)!);
  }

  function startDump(node: string, p: DumpParams, total: number) {
    listen();
    fresh(node, p.repo, "dump", p.path, p.target, { total, from: p.from ?? 0, dump: p });
    void settle(node, p.repo, api.repoDump(node, p));
  }
  function startLoad(node: string, p: LoadParams, totalBytes: number) {
    listen();
    fresh(node, p.repo, "load", p.path, p.source, { totalBytes, load: p });
    void settle(node, p.repo, api.repoLoad(node, p));
  }
  async function cancel(node: string, repo: string) {
    const j = jobOf(node, repo);
    if (!j?.running || j.cancelling) return;
    update(node, repo, { cancelling: true });
    try {
      await api.dumpCancel(node, repo);
      if (!j.mine) window.setTimeout(() => void refresh(node), 800);
    } catch (e) {
      update(node, repo, { cancelling: false });
      pod.result({ id: "srv-dump-cancel", wcPath: null, tone: "err", title: () => t("没能取消"), sub: toCommandError(e).message });
    }
  }

  const fromBackend = (j: DumpJob): Job => ({
    node: j.node, repo: j.repo, op: j.op, path: j.path, place: j.place, running: j.running, cancelling: j.cancelling,
    started: j.started, finished: null, revision: j.revision, from: j.from, total: j.total, bytes: j.bytes, totalBytes: j.total_bytes,
    result: j.result as DumpResult | null, error: j.error, mine: false,
  });
  /** Pick up what the backend is doing on the node (jobs this window does not know). */
  async function refresh(node: string) {
    let list: DumpJob[];
    try {
      list = (await api.dumpStatus(node)).jobs;
    } catch {
      return;
    }
    listen();
    for (const b of list) {
      const have = jobOf(b.node, b.repo);
      if (have?.mine) continue;
      if (b.running) jobs.value = [...jobs.value.filter((j) => j !== have), fromBackend(b)];
      else if (have?.running) {
        // It finished while we were only watching.
        if (b.error?.kind === "cancelled") drop(b.node, b.repo);
        else {
          const done = { ...fromBackend(b), finished: now() };
          jobs.value = jobs.value.map((j) => (j === have ? done : j));
          report(done);
          if (b.op === "load" && sv.nodeId === b.node) void sv.refreshRepos();
        }
      }
    }
  }

  let listening = false;
  function listen() {
    if (listening) return;
    listening = true;
    void api.onDumpProgress(onProgress);
  }
  function onProgress(p: DumpProgress) {
    const j = jobOf(p.node, p.repo);
    if (p.phase === "done") {
      if (j && !j.mine) window.setTimeout(() => void refresh(p.node), 300);
      return;
    }
    if (!j) return void refresh(p.node);
    if (j.running) update(p.node, p.repo, { revision: p.revision, total: p.total || j.total, bytes: p.bytes, totalBytes: p.total_bytes || j.totalBytes });
  }

  return { jobs, dlg, jobOf, onScreen, view, close, startDump, startLoad, cancel, refresh, listen, drop };
});
