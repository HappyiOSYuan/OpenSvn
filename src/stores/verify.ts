// Repository checks (svnadmin verify) of every node: results, running checks, the queue of
// "check what was never checked". The RPC only returns when a check is over, so the state lives
// here and survives leaving the page or switching nodes.
import { defineStore } from "pinia";
import { computed, ref } from "vue";
import * as api from "../api/server";
import { toCommandError } from "../api/svn";
import type { VerifyProgress, VerifyResult } from "../api/types";
import { usePodStore } from "./pod";
import { t } from "../i18n";

export interface Check {
  node: string;
  repo: string;
  /** null: the repository itself; otherwise the backup id. */
  id: string | null;
  revision: number;
  total: number;
  cancelling: boolean;
  /** Started by this window: its RPC is still pending and settles the entry. */
  mine: boolean;
}
export interface NodeResults {
  repos: Record<string, VerifyResult>;
  backups: Record<string, Record<string, VerifyResult>>;
}

const same = (a: { node: string; repo: string }, node: string, repo: string) => a.node === node && a.repo === repo;

export const useVerifyStore = defineStore("verify", () => {
  const pod = usePodStore();
  const results = ref<Record<string, NodeResults>>({});
  const running = ref<Check[]>([]);
  const queue = ref<{ node: string; repo: string }[]>([]);
  /** Results the node could not store: kept here so that a refresh does not drop them. */
  const unsaved = new Map<string, VerifyResult>();
  const key = (node: string, repo: string, id: string | null) => `${node}\u0000${repo}\u0000${id ?? ""}`;

  const anyRunning = computed(() => running.value.length > 0);
  /** A repository and its backups share one slot. */
  const checkOf = (node: string, repo: string) => running.value.find((c) => same(c, node, repo)) ?? null;
  const resultOf = (node: string, repo: string, id: string | null = null): VerifyResult | null =>
    (id === null ? results.value[node]?.repos[repo] : results.value[node]?.backups[repo]?.[id]) ?? null;
  const queued = (node: string, repo: string) => queue.value.some((q) => same(q, node, repo));
  const queueSize = (node: string) => queue.value.filter((q) => q.node === node).length;
  /** Why a check of `repo` (or of one of its backups) cannot start now; "" when it can. */
  function blockedWhy(node: string, repo: string): string {
    const c = checkOf(node, repo);
    if (c) return c.id === null ? t("这个仓库正在检查，完成后才能再开始") : t("这个仓库的一份备份正在检查。同一个仓库和它的备份一次只能查一个");
    return queued(node, repo) ? t("已经在排队") : "";
  }

  function setResult(node: string, repo: string, id: string | null, r: VerifyResult) {
    const cur = results.value[node] ?? { repos: {}, backups: {} };
    const next: NodeResults = { repos: { ...cur.repos }, backups: { ...cur.backups } };
    if (id === null) next.repos[repo] = r;
    else next.backups[repo] = { ...next.backups[repo], [id]: r };
    results.value = { ...results.value, [node]: next };
  }
  const drop = (node: string, repo: string) => (running.value = running.value.filter((c) => !same(c, node, repo)));

  /** Read the stored results and what is running on the node. */
  async function refresh(node: string) {
    const st = await api.verifyStatus(node);
    results.value = { ...results.value, [node]: { repos: st.repos, backups: st.backups } };
    for (const [k, r] of unsaved) {
      const [n, repo, id] = k.split("\u0000");
      if (n === node) setResult(n, repo, id || null, r);
    }
    const mine = running.value.filter((c) => c.node !== node || c.mine);
    const theirs = st.running
      .filter((r) => !mine.some((c) => same(c, node, r.repo)))
      .map((r): Check => ({ node, repo: r.repo, id: r.id, revision: r.revision, total: r.total, cancelling: r.cancelling, mine: false }));
    running.value = [...mine, ...theirs];
  }

  let listening = false;
  function listen() {
    if (listening) return;
    listening = true;
    void api.onVerifyProgress(onProgress);
  }
  function onProgress(p: VerifyProgress) {
    const c = running.value.find((x) => same(x, p.node, p.repo) && x.id === p.id);
    if (c) {
      c.revision = p.revision;
      c.total = p.total;
      // Not ours (the window was reloaded): the result is stored a moment after `done`.
      if (p.phase === "done" && !c.mine) window.setTimeout(() => void refresh(p.node).catch(() => {}), 800);
    } else if (p.phase !== "done") {
      running.value = [...running.value, { node: p.node, repo: p.repo, id: p.id, revision: p.revision, total: p.total, cancelling: false, mine: false }];
    }
  }

  async function start(node: string, repo: string, id: string | null = null) {
    listen();
    if (checkOf(node, repo)) return;
    queue.value = queue.value.filter((q) => !same(q, node, repo));
    running.value = [...running.value, { node, repo, id, revision: 0, total: 0, cancelling: false, mine: true }];
    const what = () => (id === null ? repo : t("{repo} 的备份", { repo }));
    const podId = `verify-done:${key(node, repo, id)}`;
    try {
      const rep = await (id === null ? api.repoVerify(node, repo) : api.backupVerify(node, repo, id));
      const { repo: _r, id: _i, save_error, ...result } = rep;
      if (save_error) unsaved.set(key(node, repo, id), result);
      else unsaved.delete(key(node, repo, id));
      setResult(node, repo, id, result);
      drop(node, repo);
      if (save_error) pod.result({ id: podId, wcPath: null, tone: "warn", title: result.ok ? () => t("{what}完好，但结果没能保存", { what: what() }) : () => t("{what}发现问题，但结果没能保存", { what: what() }), sub: save_error.split("\n")[0] });
      else if (result.ok) pod.result({ id: podId, wcPath: null, title: () => t("{what}检查完成，数据完好", { what: what() }) });
      else pod.result({ id: podId, wcPath: null, tone: "err", title: () => t("{what}检查发现问题", { what: what() }) });
    } catch (e) {
      drop(node, repo);
      const err = toCommandError(e);
      // Cancelling is what the user asked for, not a failure.
      if (err.kind === "cancelled") pod.result({ id: podId, wcPath: null, title: () => t("已取消检查 {what}", { what: what() }) });
      else pod.result({ id: podId, wcPath: null, tone: "err", title: () => t("没能检查 {what}", { what: what() }), sub: err.message.split("\n")[0].slice(0, 120) });
    } finally {
      // A repository that had to wait for this check (its backup was being checked) can go now.
      void next(node);
    }
  }
  /** The queue of a node runs one repository at a time. */
  const queueBusy = new Set<string>();
  async function next(node: string) {
    if (queueBusy.has(node)) return;
    queueBusy.add(node);
    try {
      let q;
      while ((q = queue.value.find((x) => x.node === node && !checkOf(node, x.repo)))) await start(q.node, q.repo);
    } finally {
      queueBusy.delete(node);
    }
  }
  function checkAll(node: string, repos: string[]) {
    const fresh = repos.filter((r) => !checkOf(node, r) && !queued(node, r));
    queue.value = [...queue.value, ...fresh.map((repo) => ({ node, repo }))];
    void next(node);
  }
  function stopQueue(node: string) {
    queue.value = queue.value.filter((q) => q.node !== node);
  }
  function unqueue(node: string, repo: string) {
    queue.value = queue.value.filter((q) => !same(q, node, repo));
  }

  async function cancel(node: string, repo: string) {
    const c = checkOf(node, repo);
    if (!c || c.cancelling) return;
    c.cancelling = true;
    try {
      const res = await api.verifyCancel(node, repo);
      if (!res.cancelled && !c.mine) drop(node, repo);
      else if (!c.mine) window.setTimeout(() => void refresh(node).catch(() => {}), 800);
    } catch (e) {
      c.cancelling = false;
      pod.result({ id: "verify-cancel", wcPath: null, tone: "err", title: () => t("没能取消检查"), sub: toCommandError(e).message });
    }
  }

  return { results, running, queue, anyRunning, checkOf, resultOf, queued, queueSize, blockedWhy, refresh, listen, start, checkAll, stopQueue, unqueue, cancel };
});
