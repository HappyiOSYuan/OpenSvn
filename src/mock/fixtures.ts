// Sample data matching the design mockups (fictional project, paths and people).
import type {
  BlameLine,
  DiffFile,
  DiffLine,
  Hunk,
  MessageEntry,
  RevisionFile,
  SvnLogEntry,
  SvnStatus,
  WorkspaceEntry,
} from "../api/types";
import { RAW, type RawHunk } from "./designData";

const ROOT = "/Users/linzhiyuan/Workspace";

const SRC = "src/modules/settlement";
export const F_CLEARING = `${SRC}/service/ClearingRuleService.java`;
export const F_RATE = `${SRC}/config/渠道费率对照表.json`;
export const F_MAPPER = `${SRC}/repository/SettlementBillMapper.xml`;
export const F_REFUND = `${SRC}/validator/RefundQuotaValidator.java`;
export const F_CONFLICT = `${SRC}/reconciliation/batch/internal/handlers/OrderSettlementBatchReconciliationHandler.java`;
export const F_UNTRACKED = `${SRC}/debug/local_reconcile_sample.sql`;
export const F_UNTRACKED2 = `${SRC}/debug/tmp_dump_1215.csv`;
export const F_MISSING = `${SRC}/legacy/OldBatchTaskRunner.java`;
export const F_PNG = "docs/architecture/assets/settlement_flow_diagram.png";
export const F_BIG = `${SRC}/fixtures/reconciliation_snapshot_202612.json`;
export const F_EXPORTER = `${SRC}/report/ReconciliationReportExporter.java`;


function ws(name: string, dir: string, urlPath: string, branch: string, revision: number, addedAt: number): WorkspaceEntry {
  return {
    path: `${ROOT}/${dir}`,
    name,
    added_at: addedAt,
    url: `svn://repo.internal/commerce/${urlPath}`,
    revision,
    branch,
    error: null,
  };
}

export const workspaces: WorkspaceEntry[] = [
  ws("电商结算中心", "settlement", "settlement/trunk", "trunk", 4821, 1760000000000),
  ws("会员积分服务", "member-points", "member-points/branches/release-3.9", "branches/release-3.9", 3907, 1760000100000),
  ws("运营配置后台", "ops-console", "ops-console/trunk", "trunk", 2216, 1760000200000),
  ws("公共基础组件库", "common-lib", "common-lib/tags/v2.4.0", "tags/v2.4.0", 1088, 1760000300000),
];

export const incomingByPath: Record<string, number> = {
  [workspaces[0].path]: 3,
  [workspaces[2].path]: 1,
};

/** Files an update would change, per workspace (the main one: see incomingFilesMain). */
export const incomingFilesByPath: Record<string, number> = {
  [workspaces[2].path]: 2,
};
export const incomingFilesMain = 5;

function st(path: string, status: string): SvnStatus {
  return { path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: status === "conflicted" ? [`${path}.mine`, `${path}.r4820`, `${path}.r4821`] : [] };
}

export const statusFirst: SvnStatus[] = [
  st(F_CONFLICT, "conflicted"),
  st(F_CLEARING, "modified"),
  st(F_RATE, "modified"),
  st(F_MAPPER, "modified"),
  st(F_REFUND, "added"),
  st(F_UNTRACKED, "unversioned"),
  st(F_MISSING, "missing"),
];

export const diffClearingRule: DiffFile = {
  path: "src/modules/settlement/service/ClearingRuleService.java",
  binary: false,
  too_large: null,
  added: 5,
  removed: 3,
  props: [],
  hunks: [
    {
      header: "@@ -40,16 +40,18 @@ public ClearingRule resolve(SettleContext ctx)",
      old_start: 40,
      old_len: 16,
      new_start: 40,
      new_len: 18,
      lines: [
        { kind: "ctx", old_no: 40, new_no: 40, text: "public ClearingRule resolve(SettleContext ctx) {" },
        { kind: "ctx", old_no: 41, new_no: 41, text: "    ClearingRule rule = ruleCache.get(ctx.channelCode());" },
        { kind: "ctx", old_no: 42, new_no: 42, text: "    if (rule == null) {" },
        { kind: "del", old_no: 43, new_no: null, text: "        rule = ruleRepo.findDefault();" },
        { kind: "add", old_no: null, new_no: 43, text: "        rule = ruleRepo.findByChannelType(ctx.channelType());" },
        { kind: "ctx", old_no: 44, new_no: 44, text: "    }" },
        { kind: "del", old_no: 45, new_no: null, text: "    BigDecimal fee = rule.feeRate().multiply(ctx.amount());" },
        { kind: "add", old_no: null, new_no: 45, text: "    BigDecimal fee = rule.feeRate()" },
        { kind: "add", old_no: null, new_no: 46, text: "        .multiply(ctx.amount())" },
        { kind: "add", old_no: null, new_no: 47, text: "        .setScale(2, RoundingMode.HALF_UP);" },
        { kind: "ctx", old_no: 46, new_no: 48, text: "    if (ctx.isCrossBorder()) {" },
        { kind: "ctx", old_no: 47, new_no: 49, text: "        fee = fee.add(rule.crossBorderSurcharge());" },
        { kind: "ctx", old_no: 48, new_no: 50, text: "    }" },
        { kind: "del", old_no: 49, new_no: null, text: "    auditLogger.record(ctx.batchNo(), fee);" },
        { kind: "add", old_no: null, new_no: 51, text: "    auditLogger.record(ctx.batchNo(), rule.id(), fee);" },
        { kind: "ctx", old_no: 50, new_no: 52, text: "    return rule.withFee(fee);" },
        { kind: "ctx", old_no: 51, new_no: 53, text: "}" },
      ],
    },
  ],
};

const REF_NOW = new Date("2026-12-16T00:00:00");
export const refNow = () => REF_NOW;
const p2 = (n: number) => String(n).padStart(2, "0");
/** Local time without a zone suffix, so the screenshots read the same in every time zone. */
function localIso(d: Date): string {
  return `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}T${p2(d.getHours())}:${p2(d.getMinutes())}:00`;
}

function entry(revision: number, author: string, date: string, message: string, n: number): SvnLogEntry {
  return {
    revision,
    author,
    date,
    message,
    changed_paths: Array.from({ length: n }, (_, i) => ({
      path: `/commerce/settlement/trunk/src/modules/settlement/file${i + 1}.java`,
      action: i === 0 ? "M" : "A",
      kind: "file",
    })),
  };
}

const AUTHORS = ["林致远", "陈思琪", "周明浩", "赵文静"];
const OLDER_MESSAGES = [
  "调整日切任务的并发度配置并补充压测说明",
  "修复退款单金额四舍五入后与渠道对账单差一分的问题",
  "对账差异明细表新增渠道流水号索引",
  "清理已下线渠道的费率配置与过期定时任务",
  "补充结算单导出接口的参数校验和单元测试",
  "升级日志组件并统一批次号打印格式",
  "修正跨境手续费在汇率日切时的取值顺序",
  "增加清算任务失败后的告警接收人配置",
  "抽取渠道适配器公共的签名校验逻辑",
  "优化账单归档查询的分页游标实现",
  "为幂等键表补充过期清理任务",
  "对账报表增加按商户维度的汇总开关",
];

function buildLog(): SvnLogEntry[] {
  const head: SvnLogEntry[] = [
    entry(4821, "林致远", "2026-12-15T14:20:00", "修复跨境渠道对账批次容差计算边界，同步更新费率对照表", 4),
    entry(4819, "陈思琪", "2026-12-14T19:05:00", "补齐清算日切重试任务的幂等键校验，避免重复入账", 6),
    entry(4816, "周明浩", "2026-12-13T11:42:00", "抽离账单明细分页查询参数，降低大批量对账内存占用", 3),
    entry(4812, "林致远", "2026-12-12T16:18:00", "新增第三方支付退单状态映射与异常告警字段", 5),
    entry(4808, "赵文静", "2026-12-11T09:54:00", "统一各通道清算手续费四舍五入精度至分位后两位", 2),
    entry(4801, "周明浩", "2026-12-09T17:30:00", "结算批次任务增加按渠道并行执行开关", 14),
    entry(4796, "陈思琪", "2026-12-08T10:12:00", "修正对账差异报表导出时的中文文件名编码", 1),
    entry(4791, "周明浩", "2026-12-06T18:45:00", "补充结算批处理超时重试日志与告警上下文", 3),
    entry(4785, "林致远", "2026-12-05T15:08:00", "支持跨境多币种账单按结算日汇率折算汇总", 4),
    entry(4779, "赵文静", "2026-12-03T11:20:00", "拆分退款通道费率配置表，避免热更新锁表", 2),
    entry(4772, "陈思琪", "2026-12-01T16:34:00", "优化日切账单归档任务的批量写入事务大小", 3),
  ];
  const out = [...head];
  let rev = 4772;
  const t = new Date("2026-12-01T16:34:00").getTime();
  for (let k = 1; k <= 119; k++) {
    rev -= k % 2 ? 3 : 2;
    const when = new Date(t - k * 0.3 * 86400000);
    out.push(entry(rev, AUTHORS[(k * 7) % 4], localIso(when), OLDER_MESSAGES[(k * 5) % OLDER_MESSAGES.length], 1 + (k % 4)));
  }
  return out;
}
/** 130 revisions, newest first: enough for three pages of 50. */
export const log: SvnLogEntry[] = buildLog();

export const incomingLog: SvnLogEntry[] = [
  entry(4824, "陈思琪", "2026-12-16T10:02:00", "调整对账任务重试间隔配置", 2),
  entry(4823, "周明浩", "2026-12-16T09:30:00", "补充结算单导出的空值处理", 1),
  entry(4822, "赵文静", "2026-12-15T18:44:00", "更新渠道费率对照表中的跨境币种", 1),
];

export function revisionFiles(rev: number): RevisionFile[] {
  if (rev === 4821) {
    return [
      { path: F_CLEARING, action: "M", kind: "file" },
      { path: F_RATE, action: "M", kind: "file" },
      { path: F_CONFLICT, action: "M", kind: "file" },
      { path: `${SRC}/service/ChannelToleranceTest.java`, action: "A", kind: "file" },
    ];
  }
  if (rev === 4801) {
    const names = ["BatchRunner", "ChannelDispatcher", "ParallelSwitch", "BatchContext", "RetryPolicy", "ChannelPool", "SettleScheduler", "BatchMetrics", "BatchAuditLog", "ChannelFilter", "SwitchConfig", "TaskRegistry"];
    return [
      { path: F_CLEARING, action: "M", kind: "file" },
      { path: F_RATE, action: "M", kind: "file" },
      ...names.map((n) => ({ path: `${SRC}/service/${n}.java`, action: "M" as const, kind: "file" as const })),
    ];
  }
  if (rev === 4796) return [{ path: F_EXPORTER, action: "M", kind: "file" }];
  return [
    { path: F_CLEARING, action: "M", kind: "file" },
    { path: `${SRC}/service/Added${rev}.java`, action: "A", kind: "file" },
  ];
}

function mkHunk(h: RawHunk): Hunk {
  const m = h.header.match(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/);
  return {
    header: h.header,
    old_start: Number(m?.[1] ?? 1),
    old_len: Number(m?.[2] ?? 1),
    new_start: Number(m?.[3] ?? 1),
    new_len: Number(m?.[4] ?? 1),
    lines: h.lines.map(([kind, old_no, new_no, text]): DiffLine => ({ kind, old_no, new_no, text })),
  };
}
function fromRaw(path: string, hunks: readonly RawHunk[]): DiffFile {
  const lines = hunks.flatMap((h) => h.lines);
  return {
    path,
    binary: false,
    too_large: null,
    added: lines.filter((l) => l[0] === "add").length,
    removed: lines.filter((l) => l[0] === "del").length,
    hunks: hunks.map(mkHunk),
    props: [],
  };
}

export const diffConflict = fromRaw(F_CONFLICT, RAW.conflict as unknown as RawHunk[]);
export const diffRevClearing = fromRaw(F_CLEARING, RAW.revClearing as unknown as RawHunk[]);
export const diffRevExporter = fromRaw(F_EXPORTER, RAW.revExporter as unknown as RawHunk[]);
export const diffRate: DiffFile = fromRaw(F_RATE, [
  {
    header: "@@ -18,6 +18,7 @@",
    lines: [
      ["ctx", 18, 18, '"crossBorder": {'],
      ["ctx", 19, 19, '    "channelCode": "CB_PAY_01",'],
      ["del", 20, null, '    "feeRate": "0.0065",'],
      ["del", 21, null, '    "toleranceYuan": "0.05",'],
      ["add", null, 20, '    "feeRate": "0.0058",'],
      ["add", null, 21, '    "toleranceYuan": "0.02",'],
      ["add", null, 22, '    "strictCurrencyCheck": true,'],
      ["ctx", 22, 23, '    "settleCycleDays": 2'],
      ["ctx", 23, 24, "}"],
    ],
  },
]);
export const diffBinary: DiffFile = { path: F_PNG, binary: true, too_large: null, added: 0, removed: 0, hunks: [], props: [], size: 47104 };
export const diffTooLarge: DiffFile = { path: F_BIG, binary: false, too_large: 4404019, added: 0, removed: 0, hunks: [], props: [] };

/** A plausible diff of `added` new and `removed` old lines (all added when the file is new). */
export function genDiff(path: string, added: number, removed: number, isNew = false): DiffFile {
  const lines: DiffLine[] = [];
  let o = isNew ? 0 : 30;
  let n = 30;
  const ctx = (text: string) => lines.push({ kind: "ctx", old_no: ++o, new_no: ++n, text });
  if (!isNew) for (let i = 0; i < 3; i++) ctx(`    // context line ${i + 1}`);
  for (let i = 0; i < removed; i++) lines.push({ kind: "del", old_no: ++o, new_no: null, text: `    old statement ${i + 1}();` });
  for (let i = 0; i < added; i++) lines.push({ kind: "add", old_no: null, new_no: ++n, text: `    new statement ${i + 1}();` });
  if (!isNew) for (let i = 0; i < 3; i++) ctx(`    // context line ${i + 4}`);
  return {
    path,
    binary: false,
    too_large: null,
    added,
    removed,
    props: [],
    hunks: [{ header: isNew ? `@@ -0,0 +1,${added} @@` : `@@ -31,${3 + removed + 3} +31,${3 + added + 3} @@`, old_start: 31, old_len: 6 + removed, new_start: 31, new_len: 6 + added, lines }],
  };
}

export const diffStats = [
  { path: F_CLEARING, added: 5, removed: 3 },
  { path: F_RATE, added: 3, removed: 2 },
  { path: F_MAPPER, added: 12, removed: 4 },
  { path: F_REFUND, added: 48, removed: 0 },
];

const BLAME_SRC = RAW.blame as unknown as [number, string, string, number, string][];
export const blame: BlameLine[] = BLAME_SRC.map(([revision, author, md, line, text]) => ({
  line,
  revision,
  author,
  date: `2026-${md}T00:00:00`,
  text,
}));

export const messageHistory: MessageEntry[] = log.slice(0, 5).map((e) => ({ message: e.message, revision: e.revision, date: e.date }));

export const installLogLines: string[] = [
  "==> Downloading https://ghcr.io/v2/homebrew/core/apr/manifests/1.7.5",
  "############################################################## 100.0%",
  "==> Downloading https://ghcr.io/v2/homebrew/core/serf/manifests/1.3.10",
  "############################################################## 100.0%",
  "==> Downloading https://ghcr.io/v2/homebrew/core/subversion/manifests/1.14.5",
  "############################################################## 100.0%",
  "==> Pouring apr--1.7.5.arm64_sequoia.bottle.tar.gz",
  "==> Pouring apr-util--1.6.3_1.arm64_sequoia.bottle.tar.gz",
  "==> Pouring serf--1.3.10.arm64_sequoia.bottle.tar.gz",
  "==> Pouring subversion--1.14.5.arm64_sequoia.bottle.tar.gz",
];

export const installFailedLines: string[] = [
  "==> Pouring apr--1.7.5.arm64_sequoia.bottle.tar.gz",
  "==> Pouring apr-util--1.6.3_1.arm64_sequoia.bottle.tar.gz",
  "==> Downloading https://ghcr.io/v2/homebrew/core/subversion/blobs/sha256:8f2b91a4",
  "curl: (28) Operation timed out after 30002 milliseconds with 0 out of 0 bytes received",
  'Error: subversion: Failed to download resource "subversion"',
  "Download failed: https://ghcr.io/v2/homebrew/core/subversion/blobs/sha256:8f2b91a4",
];
