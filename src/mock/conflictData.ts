// Demo data for the conflict screens: the same nine items as DesignMockups/conflict-full
// (five conflicts, two modified, one added, one untracked).
import type { ConflictDetail, SvnLogEntry, SvnStatus } from "../api/types";
import * as fx from "./fixtures";

export const CF_HANDLER = fx.F_CONFLICT;
export const CF_RATE = fx.F_RATE;
export const CF_DIR = "src/modules/settlement";
export const CF_TREE = fx.F_MISSING;
export const CF_BIN = "GenericFramework2.1.xcworkspace/xcuserdata/ny.xcuserdatad/UserInterfaceState.xcuserstate";
export const CF_ALL = [CF_HANDLER, CF_RATE, CF_DIR, CF_TREE, CF_BIN];

const plain = (path: string, status: string, over: Partial<SvnStatus> = {}): SvnStatus => ({
  path,
  status,
  status_code: status,
  prop_status: "none",
  locked: false,
  history: false,
  switched: false,
  changelist: null,
  conflict_files: [],
  conflict_kind: null,
  conflict_kinds: [],
  ...over,
});

/** The working copy after the update, with the listed conflicts already resolved. */
export function conflictStatus(resolved: string[]): SvnStatus[] {
  const done = (p: string) => resolved.includes(p);
  const text = (p: string): SvnStatus =>
    done(p) ? plain(p, "modified") : plain(p, "conflicted", { conflict_kind: "text", conflict_kinds: ["text"], conflict_files: [`${p}.mine`, `${p}.r4821`, `${p}.r4824`] });
  return [
    text(CF_HANDLER),
    text(CF_RATE),
    done(CF_DIR)
      ? plain(CF_DIR, "normal", { prop_status: "modified" })
      : plain(CF_DIR, "normal", { prop_status: "conflicted", conflict_kind: "property", conflict_kinds: ["property"], conflict_files: [`${CF_DIR}/dir_conflicts.prej`] }),
    done(CF_TREE)
      ? plain(CF_TREE, "added", { history: true })
      : plain(CF_TREE, "conflicted", { conflict_kind: "tree", conflict_kinds: ["tree"] }),
    text(CF_BIN),
    plain(fx.F_CLEARING, "modified"),
    plain(fx.F_MAPPER, "modified"),
    plain(fx.F_REFUND, "added"),
    plain(fx.F_UNTRACKED, "unversioned"),
  ];
}

export const conflictStats = [
  { path: CF_HANDLER, added: 14, removed: 6 },
  { path: CF_RATE, added: 3, removed: 2 },
  { path: CF_TREE, added: 18, removed: 4 },
  { path: fx.F_CLEARING, added: 5, removed: 3 },
  { path: fx.F_MAPPER, added: 12, removed: 4 },
  { path: fx.F_REFUND, added: 48, removed: 0 },
];

const empty = (): ConflictDetail => ({
  kind: "text",
  kinds: ["text"],
  operation: "update",
  left_revision: 4821,
  right_revision: 4824,
  editable: false,
  fingerprint: "",
  line_ending: "lf",
  blocks: [],
  props: [],
  tree: null,
  can_accept_delete: false,
  is_dir: false,
  mine_size: null,
  theirs_size: null,
});

export function conflictDetail(file: string): ConflictDetail | null {
  switch (file) {
    case CF_HANDLER:
      return {
        ...empty(),
        editable: true,
        fingerprint: "c0ffee01",
        blocks: [
          {
            index: 0,
            start_line: 112,
            end_line: 121,
            mine: ["BigDecimal limit = toleranceService.resolve(ctx.channelType());", "if (diff.compareTo(limit) > 0) {"],
            base: ["BigDecimal limit = ctx.isCrossBorder() ? crossBorderLimit : domesticLimit;", "if (diff.compareTo(limit) >= 0) {"],
            theirs: ["BigDecimal limit = limitResolver.forChannel(ctx.channelCode());", "if (diff.compareTo(limit) >= 0) {"],
            before: ["protected void checkBatchDiff(BatchContext ctx) {", "BigDecimal diff = ctx.channelTotal().subtract(ctx.ledgerTotal()).abs();"],
            after: ["    alertDispatcher.notifyMismatch(ctx.batchNo(), diff);", "    ctx.markNeedReview(true);", "}"],
          },
          {
            index: 1,
            start_line: 172,
            end_line: 181,
            mine: ["summary.setRetryable(ctx.attemptCount() < maxRetryCount);", 'summary.setRemark("渠道对账金额差异超限");'],
            base: ["summary.setRetryable(ctx.attemptCount() < 3);", 'summary.setRemark("批次对账差异");'],
            theirs: ["summary.setRetryable(!ctx.isClosed() && ctx.attemptCount() < 5);", 'summary.setRemark("批次对账差异，待人工复核");'],
            before: ["protected ReconcileSummary buildSummary(BatchContext ctx, BigDecimal diff) {", "ReconcileSummary summary = ReconcileSummary.of(ctx.batchNo());"],
            after: ["return summary.withDiff(diff);", "}", ""],
          },
        ],
      };
    case CF_RATE:
      return {
        ...empty(),
        editable: true,
        fingerprint: "c0ffee02",
        blocks: [
          {
            index: 0,
            start_line: 19,
            end_line: 28,
            mine: ['    "feeRate": "0.0058",', '    "toleranceYuan": "0.02",'],
            base: ['    "feeRate": "0.0055",', '    "toleranceYuan": "0.01",'],
            theirs: ['    "feeRate": "0.0062",', '    "toleranceYuan": "0.03",'],
            before: ['  "crossBorder": {', '    "channelCode": "CB_PAY_01",'],
            after: ['    "strictCurrencyCheck": true,', '    "settleCycleDays": 2', "  }"],
          },
        ],
      };
    case CF_DIR:
      return {
        ...empty(),
        kind: "property",
        kinds: ["property"],
        is_dir: true,
        props: [{ name: "svn:ignore", mine: "build\n*.log", base: "build", theirs: "build\ndist" }],
      };
    case CF_TREE:
      return {
        ...empty(),
        kind: "tree",
        kinds: ["tree"],
        can_accept_delete: true,
        tree: {
          reason: "edit",
          action: "delete",
          victim_kind: "file",
          incoming_kind: "none",
          description: "local file edit, incoming file delete or move upon update",
        },
      };
    case CF_BIN:
      return { ...empty(), kind: "binary", kinds: ["binary"], mine_size: 43827, theirs_size: 40346 };
    default:
      return null;
  }
}

const SERVER: Record<string, Pick<SvnLogEntry, "message" | "date">> = {
  [CF_HANDLER]: { message: "对账容差改为按渠道类型解析，并补充差异复核备注", date: "2026-12-15T15:42:00" },
  [CF_RATE]: { message: "调整跨境渠道费率和容差", date: "2026-12-15T15:20:00" },
  [CF_DIR]: { message: "忽略前端构建产物目录", date: "2026-12-15T14:50:00" },
  [CF_TREE]: { message: "清理已下线的旧批次任务调度器，统一迁至新对账处理器。", date: "2026-12-15T16:08:00" },
  [CF_BIN]: { message: "更新工程界面状态文件", date: "2026-12-15T16:30:00" },
};

export function serverEntry(file: string | null | undefined): SvnLogEntry[] {
  const s = file ? SERVER[file] : undefined;
  if (!s) return [];
  return [{ revision: 4824, author: "陈思琪", changed_paths: [], ...s }];
}
