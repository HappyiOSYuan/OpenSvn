// Demo data of the server-side scheduled backup and of repository export / import. Scenarios
// `srv-sched-<state>` set the state of the remote node's schedule; `srv-dump*` drive export / import
// (`srv-dump-slow` never finishes on its own, `-exists`, `-fail`, `-prop`, `-long` name the outcome).
import type { DumpJob, ScheduleRepoResult, ScheduleStatus } from "../api/types";
import { addDemoRepo, opsRepos, repos } from "./serverData";

const scenario = (new URLSearchParams(window.location.search).get("scenario") ?? "").replace(/-(dark|small)$/, "");
const has = (k: string) => scenario.split("-").includes(k);
const sleep = (ms: number) => new Promise((r) => window.setTimeout(r, ms));
const fail = (kind: string, message: string) => ({ kind, code: null, message });
const now = () => Math.floor(Date.now() / 1000);
const LONG = "svnadmin: E000013: 无法创建目录 /srv/svn-backup/enterprise-settlement-reconciliation-v2x/20261221-030000：Permission denied。备份目录的属主是 root，登录账号 ops 没有写权限；请让管理员执行 chown -R ops /srv/svn-backup 后重试，或者在节点设置里换一个该账号可写的备份目录，然后预览并更新服务器上的定时任务。";
const big = scenario === "srv-sched-stress";
const SIZE = 3 * 1024 ** 3;

const results = (failures: number): ScheduleRepoResult[] =>
  Array.from({ length: big ? 60 : 8 }, (_, i) => {
    const repo = i === 0 ? "enterprise-settlement-reconciliation-v2x" : `ops-service-${String(i).padStart(2, "0")}`;
    const ok = i >= failures;
    return { repo, ok, id: ok ? `20261221-0300${String(i).padStart(2, "0")}` : null, error: ok ? null : LONG };
  });

const off = 8 * 3600;
const wall = (t: number) => new Date((t + off) * 1000).toISOString().slice(0, 16).replace("T", " ");
function status(p: Partial<ScheduleStatus> = {}): ScheduleStatus {
  const t = now();
  const next = (Math.floor((t + off) / 86400) + 1) * 86400 + 3 * 3600 - off;
  return {
    installed: true,
    stale: false,
    stale_reasons: [],
    time: "03:00",
    weekdays: [],
    keep: 7,
    script_dir: "/srv/svn-backup/.opensvn",
    next_run: next,
    next_run_text: wall(next),
    missed: false,
    missed_at: null,
    running: false,
    running_repo: null,
    last_run: { started: next - 86400, finished: next - 86400 + 292, trigger: "cron", error: null, repos: results(0) },
    cron: { available: true, allowed: true, daemon: "running", reason: null },
    timezone: { name: "CST", offset: "+0800", now: t, now_text: wall(t) },
    ...p,
  };
}
const none = () => status({ installed: false, time: null, keep: null, script_dir: null, next_run: null, next_run_text: null, last_run: null });
function initial(): ScheduleStatus {
  const s = status();
  if (has("ok")) return s;
  if (has("partial") || big) return status({ last_run: { ...s.last_run!, repos: results(2) } });
  if (has("stale")) return status({ stale: true, stale_reasons: ["备份目录变了", "脚本有新版本或被改过"] });
  if (has("nocron")) return { ...none(), cron: { available: false, allowed: true, daemon: "unknown", reason: "sh: crontab: not found" } };
  if (has("denied")) return { ...none(), cron: { available: true, allowed: false, daemon: "running", reason: "You (ops) are not allowed to use this program (crontab)" } };
  if (has("stopped")) return status({ cron: { available: true, allowed: true, daemon: "stopped", reason: "cron 服务没有在运行" } });
  if (has("unknown")) return status({ cron: { available: true, allowed: true, daemon: "unknown", reason: null } });
  if (has("missed")) return status({ missed: true, missed_at: now() - 10 * 3600 });
  if (has("running")) return status({ running: true, running_repo: "ops-service-03" });
  if (has("fatal")) return status({ last_run: { ...s.last_run!, error: "备份目录所在磁盘已满", repos: [] } });
  if (has("cut")) return status({ last_run: { ...s.last_run!, finished: null, repos: results(0).slice(0, 3) } });
  if (has("never")) return status({ last_run: null });
  return none();
}
let sched: ScheduleStatus | null = null;
let runCancelled = false;
// `srv-dump-restored`: an export of r100000 to r128400 is halfway when the page loads.
let jobs: DumpJob[] = has("restored")
  ? [{ node: "ssh-3f8a21c4", repo: "ops-console", op: "dump", path: "/srv/dumps/billing.dump", place: "server", running: true, cancelling: false, started: now() - 60, revision: 114200, from: 100000, total: 128400, bytes: 512 * 1024 ** 2, total_bytes: 0, result: null, error: null }]
  : [];
const cancelled = new Set<string>();

type Emit = (e: string, p: unknown) => void;

async function runSchedule(node: string, emit: Emit) {
  if (has("busy")) throw fail("server_busy", "服务器上另一个备份正在进行");
  runCancelled = false;
  const list = results(0);
  for (const r of list) {
    emit("schedule-progress", { node, phase: "start", repo: r.repo, line: "" });
    await sleep(has("slow") ? 1500 : 60);
    if (runCancelled) {
      emit("schedule-progress", { node, phase: "done", repo: null, line: "" });
      throw fail("cancelled", "已取消");
    }
    emit("schedule-progress", { node, phase: "ok", repo: r.repo, line: "" });
  }
  emit("schedule-progress", { node, phase: "done", repo: null, line: "" });
  const last = { started: now() - 5, finished: now(), trigger: "manual", error: null, repos: list };
  sched = { ...sched!, last_run: last };
  return last;
}

async function runJob(node: string, a: Record<string, any>, op: "dump" | "load", emit: Emit) {
  const place = (op === "dump" ? a.target : a.source) as "local" | "server";
  if (op === "dump" && has("exists") && !a.overwrite && !/-\d+\.dump$/.test(a.path)) throw fail("duplicate_name", `文件已经存在：${a.path}`);
  const all = [...repos, ...opsRepos];
  const youngest = op === "dump" ? (a.to ?? all.find((r) => r.name === a.repo)?.youngest ?? 400) : 400;
  const from: number = op === "dump" ? (a.from ?? 0) : 0;
  const job: DumpJob = { node, repo: a.repo, op, path: a.path, place, running: true, cancelling: false, started: now(), revision: 0, from, total: op === "dump" ? youngest : 0, bytes: 0, total_bytes: op === "load" ? SIZE : 0, result: null, error: null };
  jobs = [...jobs.filter((j) => j.node !== node || j.repo !== a.repo), job];
  const key = `${node}:${a.repo}`;
  cancelled.delete(key);
  const send = (phase: string) => emit("dump-progress", { node, repo: a.repo, op, phase, revision: job.revision, from: job.from, total: job.total, bytes: job.bytes, total_bytes: job.total_bytes });
  send("start");
  const end = (p: Partial<DumpJob>) => {
    Object.assign(job, p, { running: false });
    send("done");
  };
  const steps = 10;
  for (let i = 1; i <= steps; i++) {
    // Slow jobs stop moving after the third step until they are cancelled.
    do await sleep(80);
    while (has("slow") && i > 3 && !cancelled.has(key));
    if (cancelled.has(key)) break;
    job.revision = from + Math.round(((youngest - from) * i) / steps);
    job.bytes = Math.round((SIZE * i) / steps);
    send("run");
    const err = has("prop") && op === "load" && !a.bypassPropValidation && i === 3 ? fail("load_prop_invalid", "导出文件里有不规范的属性（换行符或编码），导入没有完成。可以跳过属性检查后重试。\nsvnadmin: E125005: Cannot accept non-LF line endings in 'svn:log' property") : has("fail") && i === 4 ? fail("other", `${op === "dump" ? "导出" : "导入"}没有完成：${LONG}`) : null;
    if (err) {
      end({ error: err as DumpJob["error"] });
      throw err;
    }
  }
  if (cancelled.has(key)) {
    const e = has("stuck") && op === "load" ? fail("other", `导入已取消，但没能删除这次新建的半成品仓库，请手动检查：/srv/svn/${a.repo}`) : fail("cancelled", "已取消");
    end({ error: e as DumpJob["error"] });
    throw e;
  }
  let result: unknown;
  if (op === "dump") result = { path: a.path, target: place, bytes: SIZE, revision_from: a.from ?? 0, revision_to: youngest, warnings: a.from ? ["svnadmin: warning: 这段版本引用了更早的版本"] : [] };
  else {
    const made = { name: a.repo, path: `/srv/svn/${a.repo}`, size_bytes: SIZE, youngest, last_date: new Date().toISOString(), last_author: "lin.zy", last_message: "导入", uuid: "5b1c2d3e-0000-4a1b-9c2d-3e4f5a6b7c8d" };
    addDemoRepo(node, made);
    result = made;
  }
  end({ result });
  return result;
}

export function dumpMock(cmd: string, a: Record<string, any>, emit: Emit): unknown {
  switch (cmd) {
    case "server_schedule_get": {
      sched ??= initial();
      if (has("unreachable")) throw fail("ssh_unreachable", "ssh: connect to host 10.20.8.14 port 22: Connection refused");
      return sleep(150).then(() => sched);
    }
    case "server_schedule_preview": {
      const [h, m] = String(a.time).split(":").map(Number);
      const days = a.weekdays?.length ? a.weekdays.join(",") : "*";
      const old = sched?.installed ? "# OPENSVN-BACKUP root=/srv/svn\n0 3 * * * /bin/sh '/srv/svn-old/.opensvn/backup.sh' >/dev/null 2>&1 # OPENSVN-BACKUP\n" : "";
      return sleep(150).then(() => ({
        script_path: "/srv/svn-backup/.opensvn/backup.sh",
        script: "#!/bin/sh\n# OPENSVN-BACKUP-SCRIPT 1\n# Written by OpenSvn. Do not edit; change the schedule in OpenSvn and save again.\n",
        conf_path: "/srv/svn-backup/.opensvn/backup.conf",
        conf: `ROOT='/srv/svn'\nBACKUP='/srv/svn-backup'\nKEEP=${a.keep}\n`,
        crontab_before: `30 4 * * 0 /usr/local/bin/clean-temp.sh\n${old}`,
        crontab_after: `30 4 * * 0 /usr/local/bin/clean-temp.sh\n# OPENSVN-BACKUP root=/srv/svn\n${m} ${h} * * ${days} /bin/sh '/srv/svn-backup/.opensvn/backup.sh' >/dev/null 2>&1 # OPENSVN-BACKUP\n`,
      }));
    }
    case "server_schedule_save":
      sched = status({ time: a.time, weekdays: a.weekdays ?? [], keep: a.keep, last_run: sched?.last_run ?? null });
      return sleep(150).then(() => sched);
    case "server_schedule_remove":
      sched = { ...none(), last_run: sched?.last_run ?? null };
      return sleep(150).then(() => sched);
    case "server_schedule_run":
      return runSchedule(a.node, emit);
    case "server_schedule_cancel":
      runCancelled = true;
      return { cancelled: true };
    case "server_schedule_log":
      return Array.from({ length: big ? 1500 : 6 }, (_, i) => (i % 5 === 4 ? `2026-12-21 03:0${i % 6}:00 仓库 ops-service-01 备份没有完成：${LONG}` : `2026-12-21 03:00:${String(i % 60).padStart(2, "0")} 仓库 ops-service-${i % 8} 备份完成`)).join("\n");
    case "repo_load_check": {
      const p = String(a.path);
      if (p.includes("missing")) throw fail("not_found", `读不到文件 ${p}：No such file or directory`);
      const problem = p.endsWith(".gz") ? ["compressed", "这是 gzip 压缩过的文件，请先解压再导入"] : p.includes("notes") ? ["not_dump", "这不是 svnadmin 的导出（dump）文件"] : p.includes("incr") ? ["incremental", "这是增量导出：第一个版本是 r120，内容依赖更早的版本，不能单独导入。请用完整的导出文件。"] : null;
      return sleep(100).then(() => ({ bytes: SIZE, first_revision: problem?.[0] === "incremental" ? 120 : problem ? null : 0, uuid: problem ? null : "8f3c2a10-4b92-4d7e-9c12-6e40a81d2b05", format: 2, problem: problem?.[0] ?? null, message: problem?.[1] ?? null }));
    }
    case "repo_dump":
      return runJob(a.node, a, "dump", emit);
    case "repo_load":
      return runJob(a.node, a, "load", emit);
    case "dump_status":
      return { jobs: jobs.filter((j) => j.node === a.node).map((j) => ({ ...j })) };
    case "dump_cancel": {
      // `-stuck`: cancelled, but the half made repository could not be removed.
      cancelled.add(`${a.node}:${a.repo}`);
      const j = jobs.find((x) => x.node === a.node && x.repo === a.repo);
      if (j) j.cancelling = true;
      return { cancelled: true };
    }
    default:
      return undefined;
  }
}
