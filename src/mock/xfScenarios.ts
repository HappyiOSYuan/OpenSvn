// Demo scenarios of the transfer progress (npm run dev:mock, ?scenario=xf-...). The ids follow
// DesignMockups/transfer/index.html (the state list), with the xf- prefix.
import type { Router } from "vue-router";
import { usePodStore } from "../stores/pod";
import { useTransferStore, type XfRow, type XfSession } from "../stores/transfer";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { markRaw } from "vue";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (id: string, board: string): S[] => [
  { name: `xf-${id}`, board },
  { name: `xf-${id}-dark`, board: `${board}（深色）`, theme: "dark" },
  { name: `xf-${id}-small`, board: `${board}（最小窗口）`, size: [960, 600] },
];
const LIST: [string, string][] = [
  ["c-prep", "传输：提交，准备（比对改动）"],
  ["c-up", "传输：提交，上传中 12 / 40"],
  ["c-up-bin", "传输：提交，上传大的二进制文件"],
  ["c-write", "传输：提交，写入版本库"],
  ["c-confirm", "传输：提交，确认取消（面板里）"],
  ["c-confirm-pod", "传输：提交，确认取消（面板收起，在状态舱里）"],
  ["c-done", "传输：提交完成"],
  ["c-fail", "传输：提交失败，连接中断"],
  ["c-cancelled", "传输：已取消提交"],
  ["c-big", "传输：提交 5000 个文件"],
  ["c-inline", "传输：提交页就地，上传中"],
  ["c-inline-done", "传输：提交页就地，完成"],
  ["u-scan", "传输：更新，比对服务器"],
  ["u-run", "传输：更新，下载并写入（有大小）"],
  ["u-nosize", "传输：更新 412 个文件（没有大小）"],
  ["u-confirm", "传输：更新，确认停止"],
  ["u-stopped", "传输：更新已停止"],
  ["u-done", "传输：更新完成，有 2 个冲突"],
  ["pod-only", "传输：只看状态舱（面板收起）"],
];
export const xfScenarios: S[] = LIST.flatMap(([id, board]) => b(id, board));
export const isXf = (name: string) => name.startsWith("xf-");

const KB = 1024;
const MB = 1024 * 1024;
type Seed = [string, string, string, number, number?];
const COMMIT_SEED: Seed[] = [
  ["M", "SettlementFeeCalculator.java", "src/modules/settlement/fee", 48.2 * KB],
  ["M", "FeeRuleResolver.java", "src/modules/settlement/fee", 21.6 * KB],
  ["A", "ChannelFeeTier.java", "src/modules/settlement/fee", 6.4 * KB],
  ["M", "SettlementService.java", "src/modules/settlement", 63.1 * KB],
  ["M", "SettlementController.java", "src/modules/settlement/api", 18.9 * KB],
  ["A", "SettlementBatchJob.java", "src/modules/settlement/job", 14.2 * KB],
  ["M", "application-prod.yml", "src/main/resources", 7.8 * KB],
  ["M", "application-test.yml", "src/main/resources", 6.1 * KB],
  ["A", "V48__fee_tier.sql", "src/main/resources/db/migration", 3.3 * KB],
  ["M", "settle-logo.png", "assets/brand", 171 * KB, 1],
  ["A", "fee-tier-banner.png", "assets/brand", 1.84 * MB, 1],
  ["M", "RefundReconciler.java", "src/modules/refund", 29.7 * KB],
  ["D", "LegacyFeeHelper.java", "src/modules/settlement/fee", 0],
  ["M", "RefundExportTask.java", "src/modules/refund/export", 16.4 * KB],
  ["A", "RefundTemplate.xlsx", "docs/templates", 412 * KB, 1],
  ["M", "OrderSnapshot.java", "src/modules/order/model", 11.2 * KB],
  ["M", "OrderSnapshotMapper.xml", "src/main/resources/mapper", 9.6 * KB],
  ["R", "ChannelCode.java", "src/modules/common/enums", 4.1 * KB],
  ["M", "MoneyUtils.java", "src/modules/common/util", 12.8 * KB],
  ["A", "MoneyUtilsTest.java", "src/test/java/common/util", 8.9 * KB],
  ["M", "SettlementFeeCalculatorTest.java", "src/test/java/settlement/fee", 31.5 * KB],
  ["A", "FeeRuleResolverTest.java", "src/test/java/settlement/fee", 17.2 * KB],
  ["M", "pom.xml", "", 22.4 * KB],
  ["A", "settlement-flow.pdf", "docs/design", 2.31 * MB, 1],
  ["M", "README.md", "docs", 5.2 * KB],
  ["M", "CHANGELOG.md", "", 14.6 * KB],
  ["D", "old-fee-table.csv", "docs/archive", 0],
  ["M", "logback-spring.xml", "src/main/resources", 3.9 * KB],
  ["A", "fee_tier_seed.csv", "src/main/resources/seed", 286 * KB],
  ["M", "WithdrawService.java", "src/modules/withdraw", 38.4 * KB],
  ["M", "WithdrawLimitChecker.java", "src/modules/withdraw", 9.1 * KB],
  ["A", "settle-report-cover.jpg", "assets/report", 964 * KB, 1],
  ["M", "ReportAssembler.java", "src/modules/report", 27.3 * KB],
  ["M", "ReportQuery.java", "src/modules/report", 8.4 * KB],
  ["A", "DailySettleReport.java", "src/modules/report/daily", 19.6 * KB],
  ["M", "messages_zh_CN.properties", "src/main/resources/i18n", 41.7 * KB],
  ["M", "messages_en.properties", "src/main/resources/i18n", 38.2 * KB],
  ["D", "FeeDebugController.java", "src/modules/settlement/api", 0],
  ["M", "docker-compose.yml", "deploy", 2.6 * KB],
  ["M", "settle-center.env.example", "deploy", 1.4 * KB],
];
const UPDATE_SEED: Seed[] = [
  ["U", "OrderService.java", "src/modules/order", 52.4 * KB],
  ["U", "OrderController.java", "src/modules/order/api", 21.3 * KB],
  ["A", "OrderAuditLog.java", "src/modules/order/audit", 7.6 * KB],
  ["G", "SettlementFeeCalculator.java", "src/modules/settlement/fee", 49.1 * KB],
  ["U", "PaymentGateway.java", "src/modules/payment", 33.9 * KB],
  ["C", "application-prod.yml", "src/main/resources", 8.0 * KB],
  ["U", "ChannelRouter.java", "src/modules/payment/channel", 18.2 * KB],
  ["A", "V49__order_audit.sql", "src/main/resources/db/migration", 2.7 * KB],
  ["D", "PaymentRetryOld.java", "src/modules/payment", 0],
  ["U", "settle-logo.png", "assets/brand", 168 * KB, 1],
  ["U", "MemberPointsClient.java", "src/modules/integration/points", 14.5 * KB],
  ["A", "order-audit-flow.png", "docs/design", 612 * KB, 1],
  ["C", "SettlementController.java", "src/modules/settlement/api", 19.4 * KB],
  ["U", "pom.xml", "", 22.9 * KB],
  ["U", "messages_zh_CN.properties", "src/main/resources/i18n", 42.3 * KB],
  ["G", "MoneyUtils.java", "src/modules/common/util", 13.1 * KB],
  ["U", "OrderServiceTest.java", "src/test/java/order", 36.8 * KB],
  ["A", "OrderAuditLogTest.java", "src/test/java/order/audit", 9.4 * KB],
  ["U", "CHANGELOG.md", "", 15.2 * KB],
  ["U", "docker-compose.yml", "deploy", 2.8 * KB],
];
const MODS = ["order", "settlement", "refund", "payment", "withdraw", "report", "member", "common", "risk", "invoice"];
const SUBS = ["api", "service", "model", "mapper", "job", "util", "audit", "export", "dto", "event"];
const WORDS = ["Order", "Fee", "Refund", "Channel", "Batch", "Ledger", "Invoice", "Risk", "Point", "Report", "Account", "Payout", "Merchant", "Tax"];
const KINDS = ["Service", "Controller", "Mapper", "Dto", "Job", "Validator", "Assembler", "Client", "Event", "Query", "Test", "Config"];
function gen(n: number, update: boolean, seed: number): Seed[] {
  const out: Seed[] = [];
  let r = seed;
  const rnd = () => (r = (r * 9301 + 49297) % 233280) / 233280;
  for (let i = 0; i < n; i++) {
    const m = MODS[i % MODS.length];
    const s = SUBS[(i * 7) % SUBS.length];
    const nm = WORDS[(i * 3) % WORDS.length] + WORDS[(i * 5 + 2) % WORDS.length] + KINDS[(i * 11) % KINDS.length] + ".java";
    let act = update ? (rnd() < 0.78 ? "U" : rnd() < 0.5 ? "A" : rnd() < 0.7 ? "G" : "D") : rnd() < 0.7 ? "M" : rnd() < 0.8 ? "A" : "D";
    if (update && i % 173 === 91) act = "C";
    out.push([act, nm, `src/modules/${m}/${s}`, act === "D" ? 0 : (3 + rnd() * 40) * KB]);
  }
  return out;
}

let n = 0;
function rowsOf(seed: Seed[], sized: boolean): XfRow[] {
  return seed.map(([act, name, dir, size, bin], i) => ({
    path: dir ? `${dir}/${name}` : name,
    name,
    dir,
    act,
    size: sized && act !== "D" ? Math.round(size) : null,
    bin: !!bin,
    isDir: false,
    content: act !== "D",
    st: "wait" as const,
    p: 0,
    planIdx: i,
    doneAt: 0,
  }));
}

/** A session in the middle of the work: rows before `idx` done, `idx` running at `partial`. */
function session(o: { op: "commit" | "update"; seed: Seed[]; sized?: boolean; phase: XfSession["phase"]; idx?: number; partial?: number; wcPath: string; wcName: string; branch: string; seconds?: number; speed?: number; done?: boolean; inline?: boolean }): XfSession {
  const sized = o.sized !== false;
  const rows = rowsOf(o.seed, sized);
  const total = rows.reduce((a, r) => a + (r.size ?? 0), 0);
  const idx = o.idx ?? 0;
  const partial = o.partial ?? 0;
  let bytes = 0;
  rows.forEach((r, i) => {
    if (o.done || i < idx) {
      r.st = r.act === "C" ? "conf" : "done";
      r.p = 1;
      bytes += r.size ?? 0;
    } else if (i === idx && !o.done && ["upload", "run"].includes(o.phase)) {
      r.st = "run";
      r.p = partial;
      bytes += (r.size ?? 0) * partial;
    }
  });
  if (o.phase === "write") rows.forEach((r) => ((r.st = "done"), (r.p = 1)));
  const startedAt = Date.now() - (o.seconds ?? 3.1) * 1000;
  const content = rows.filter((r) => r.content).length;
  const s: XfSession = {
    id: `xf-seed-${++n}`,
    op: o.op,
    wcPath: o.wcPath,
    wcName: o.wcName,
    branch: o.branch,
    subtitle: "结算费率按渠道分档，补齐退款对账",
    phase: o.phase,
    inline: !!o.inline,
    rows: markRaw(rows),
    hasPlan: true,
    bytesTotal: sized ? total : null,
    bytesDone: Math.round(bytes),
    bytesShown: Math.round(bytes),
    filesDone: o.op === "commit" ? rows.slice(0, idx).filter((r) => r.content).length : idx,
    filesTotal: o.op === "commit" ? content : rows.length,
    scanN: o.phase === "prep" ? 18 : rows.length,
    curPath: rows[idx]?.path ?? "",
    startedAt,
    endedAt: o.done ? startedAt + (o.seconds ?? 7.2) * 1000 : null,
    advancedAt: startedAt,
    firstBytesAt: startedAt,
    speed: sized ? (o.speed ?? 1.1 * MB) : null,
    revision: o.done ? (o.op === "commit" ? 4830 : 4829) : null,
    fromRev: o.op === "update" ? 4826 : null,
    toRev: o.op === "update" ? 4829 : null,
    conflicts: o.done ? rows.filter((r) => r.act === "C").map((r) => r.path) : [],
    snapshotId: null,
    error: "",
    stopAt: 0,
    confirm: false,
    cancelling: false,
    order: markRaw(rows.slice()),
    podId: "",
    dismissed: false,
    retry: null,
    resultsIn: o.op,
  };
  return s;
}

type H = { waitFor: (cond: () => unknown, ms?: number) => Promise<void>; sleep: (ms: number) => Promise<unknown>; path: string; name: string };

export async function runXfScenario(router: Router, h: H): Promise<boolean> {
  if (!isXf(h.name)) return false;
  const id = h.name.replace(/-(dark|small)$/, "").replace(/^xf-/, "");
  const { waitFor, sleep, path } = h;
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const pod = usePodStore();
  const tf = useTransferStore();
  await waitFor(() => ws.currentPath === path);
  const inline = id.startsWith("c-inline");
  await router.replace(inline ? "/commit" : "/workspace");
  await waitFor(() => wc.snap(path));
  await sleep(500);
  tf.reset();
  tf.freeze(true);
  pod.freeze(true);
  const meta = ws.list.find((w) => w.path === path);
  const base = { wcPath: path, wcName: meta?.name ?? "电商结算中心", branch: "trunk" };
  const commit = (o: Partial<Parameters<typeof session>[0]>) => session({ op: "commit", seed: COMMIT_SEED, phase: "upload", ...base, ...o });
  const update = (o: Partial<Parameters<typeof session>[0]>) => session({ op: "update", seed: UPDATE_SEED, phase: "run", ...base, ...o });
  const big = gen(5000, false, 7);
  const upd = gen(412, true, 3);
  let s: XfSession;
  let open = true;
  switch (id) {
    case "c-prep":
      s = commit({ phase: "prep", seconds: 1.2 });
      s.rows.forEach((r) => ((r.st = "wait"), (r.p = 0)));
      break;
    case "c-up":
      s = commit({ idx: 11, partial: 0.42 });
      break;
    case "c-up-bin":
      s = commit({ idx: 23, partial: 0.36, seconds: 4.6, speed: 1.08 * MB });
      break;
    case "c-write":
      s = commit({ phase: "write", seconds: 6.4 });
      s.bytesDone = s.bytesShown = s.bytesTotal ?? 0;
      break;
    case "c-confirm":
      s = commit({ idx: 11, partial: 0.42 });
      s.confirm = true;
      break;
    case "c-confirm-pod":
      s = commit({ idx: 11, partial: 0.42 });
      s.confirm = true;
      open = false;
      break;
    case "c-done":
      s = commit({ phase: "done", done: true });
      break;
    case "c-fail":
      s = commit({ phase: "fail", idx: 16, partial: 0.3, seconds: 4 });
      s.error = "连接中断：svn.yunhe-tech.cn 没有响应";
      s.rows[16].st = "fail";
      s.endedAt = s.startedAt + 4000;
      break;
    case "c-cancelled":
      s = commit({ phase: "cancelled", idx: 11, partial: 0, seconds: 3 });
      s.endedAt = s.startedAt + 3000;
      open = false;
      break;
    case "c-big":
      s = commit({ seed: big, idx: 1873, partial: 0.5, seconds: 268, speed: 1.26 * MB });
      break;
    case "c-inline":
      s = commit({ idx: 11, partial: 0.42 });
      open = false;
      break;
    case "c-inline-done":
      s = commit({ phase: "done", done: true });
      open = false;
      break;
    case "u-scan":
      s = update({ phase: "scan", seconds: 1.4, sized: false });
      s.rows = markRaw([]);
      s.hasPlan = false;
      s.filesTotal = null;
      s.bytesTotal = null;
      break;
    case "u-run":
      s = update({ idx: 8, partial: 0.5, seconds: 1.4, speed: 0.86 * MB });
      break;
    case "u-nosize":
      s = update({ seed: upd, sized: false, idx: 127, seconds: 4.2 });
      break;
    case "u-confirm":
      s = update({ seed: upd, sized: false, idx: 127, seconds: 4.2 });
      s.confirm = true;
      break;
    case "u-stopped":
      s = update({ seed: upd, sized: false, phase: "stopped", idx: 128, seconds: 4.3 });
      s.rows.forEach((r, i) => {
        if (i >= 128) (r.st = "skip"), (r.p = 0);
      });
      s.stopAt = 128;
      s.endedAt = s.startedAt + 4300;
      break;
    case "u-done":
      s = update({ phase: "done", done: true, seconds: 2.6 });
      break;
    default: // pod-only
      s = commit({ idx: 11, partial: 0.42 });
      open = false;
  }
  s.podId = `seed:${s.id}`;
  tf.seed(s);
  if (["upload", "run", "prep", "scan", "write"].includes(s.phase)) {
    pod.task({ id: s.podId, wcPath: path, title: "正在传输", sideText: "正在传输…" });
  }
  if (s.phase === "done" && s.op === "commit") pod.result({ id: "xf-commit-done", wcPath: path, tone: "ok", ttl: 0, title: `已提交 r${s.revision}`, sub: `${s.rows.length} 个文件`, buttons: [{ label: "详情", kind: "link", run: () => tf.openPanel(s.id) }] });
  if (s.phase === "done" && s.op === "update") pod.result({ id: "xf-update-done", wcPath: path, tone: "warn", persistent: true, title: `已更新到 r${s.revision}，${s.conflicts.length} 个文件有冲突`, buttons: [{ label: "详情", kind: "link", run: () => tf.openPanel(s.id) }, { label: "去解决", kind: "primary", run: () => undefined }] });
  if (open && !inline) tf.openPanel(s.id);
  if (s.phase === "done" && s.op === "update" && s.conflicts.length) await sleep(10);
  await sleep(600);
  return true;
}
