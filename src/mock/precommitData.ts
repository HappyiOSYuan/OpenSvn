// Sample data for the pre-commit check boards (DesignMockups/precommit-full): files, findings, diffs.
import type { DiffFile, DiffLine, Hunk, PrecommitFinding, SvnStatus } from "../api/types";
import * as fx from "./fixtures";

const SRC = "src/modules/settlement";
export const P_PROPS = `${SRC}/config/payment-gateway.properties`;
export const P_PDF = "docs/settlement/对账流程说明-2026Q4.pdf";
export const P_RULE = `${SRC}/validator/RefundQuotaRule.java`;
export const P_NOTIFY = `${SRC}/notify/BatchNotifySender.java`;
export const P_RECON = "web/src/pages/settlement/ReconcilePanel.tsx";

const plain = (path: string, status: string): SvnStatus => ({
  path,
  status,
  status_code: status,
  prop_status: "none",
  locked: false,
  history: false,
  switched: false,
  changelist: null,
  conflict_files: status === "conflicted" ? [`${path}.mine`, `${path}.r4820`, `${path}.r4821`] : [],
});

/** Boards with this prefix start from the check flow. */
export const isPrecommit = (name: string) => name.startsWith("precommit-");

/** Working copy of each board: 4 kinds of reminders (default), many reminders, a single one. */
export function precommitStatus(name: string): SvnStatus[] {
  if (name === "precommit-one") return [plain(fx.F_RATE, "modified"), plain(P_RECON, "modified")];
  const common = [
    plain(fx.F_CONFLICT, "conflicted"),
    plain(fx.F_CLEARING, "modified"),
    plain(fx.F_RATE, "modified"),
    plain(P_PROPS, "modified"),
    plain(fx.F_MAPPER, "modified"),
    plain(fx.F_REFUND, "added"),
    plain(fx.F_MISSING, "missing"),
  ];
  if (name === "precommit-many") return [...common, plain(P_NOTIFY, "added")];
  return [...common, plain(P_PDF, "added"), plain(P_RULE, "unversioned")];
}

const debug = (file: string, line: number, excerpt: string, rule: string): PrecommitFinding => ({ kind: "debug", file, line, excerpt, rule, size: null, sibling: null });
const SYSOUT = "System.out.println";
const secret: PrecommitFinding = { kind: "secret", file: P_PROPS, line: 14, excerpt: "gateway.secret=sk_live_••••••••9f4a", rule: "gateway.secret", size: null, sibling: null };

/** What the fake backend reports for the board; already sorted secret, debug, large, unadded. */
export function precommitFindings(name: string): PrecommitFinding[] {
  if (name === "precommit-one") return [debug(P_RECON, 67, "  console.log('reconcile payload:', batchRows);", "console.log")];
  if (name === "precommit-many") {
    return [
      secret,
      debug(fx.F_CLEARING, 49, '    System.out.println("feeRate=" + rate);', SYSOUT),
      debug(fx.F_CLEARING, 63, '    System.out.println("crossBorder=" + ctx.isCrossBorder());', SYSOUT),
      debug(fx.F_CLEARING, 88, "    e.printStackTrace();", "printStackTrace"),
      debug(fx.F_CLEARING, 104, '    System.out.println("fallback rule=" + rule.id());', SYSOUT),
      debug(fx.F_CLEARING, 127, '    System.out.println("final fee=" + fee);', SYSOUT),
      debug(fx.F_REFUND, 22, '    System.out.println("quota=" + quota);', SYSOUT),
      debug(fx.F_REFUND, 37, '    System.out.println("refund amount=" + amount);', SYSOUT),
      debug(fx.F_REFUND, 51, "    e.printStackTrace();", "printStackTrace"),
      debug(fx.F_REFUND, 74, '    System.out.println("validated=" + ok);', SYSOUT),
      debug(P_NOTIFY, 19, '    System.out.println("notify batch=" + batchId);', SYSOUT),
      debug(P_NOTIFY, 41, "    e.printStackTrace();", "printStackTrace"),
    ];
  }
  return [
    secret,
    debug(fx.F_CLEARING, 49, '    System.out.println("feeRate=" + rate);', SYSOUT),
    { kind: "large", file: P_PDF, line: null, excerpt: null, rule: null, size: 13002342, sibling: null },
    { kind: "unadded", file: P_RULE, line: null, excerpt: null, rule: null, size: null, sibling: fx.F_REFUND },
  ];
}

/** A diff that adds `hits` (new-file line numbers with their text) between a few context lines. */
function hitDiff(path: string, hits: [number, string][]): DiffFile {
  const hunks: Hunk[] = [];
  let shift = 0;
  for (const [line, text] of hits) {
    const lines: DiffLine[] = [];
    const first = line - 3;
    for (let n = first; n < line; n++) lines.push({ kind: "ctx", old_no: n - shift, new_no: n, text: n === first ? "    // ---" : "    // ..." });
    lines.push({ kind: "add", old_no: null, new_no: line, text });
    shift += 1;
    for (let n = line + 1; n <= line + 2; n++) lines.push({ kind: "ctx", old_no: n - shift, new_no: n, text: "    // ..." });
    hunks.push({ header: `@@ -${first - (shift - 1)},5 +${first},6 @@`, old_start: first - (shift - 1), old_len: 5, new_start: first, new_len: 6, lines });
  }
  return { path, binary: false, too_large: null, added: hits.length, removed: 0, props: [], hunks };
}

const CLEARING_TEXT: [number, string][] = [
  [63, '    System.out.println("crossBorder=" + ctx.isCrossBorder());'],
  [88, "    e.printStackTrace();"],
  [104, '    System.out.println("fallback rule=" + rule.id());'],
  [127, '    System.out.println("final fee=" + fee);'],
];

/** Diff shown for a file on the check boards; null falls back to the ordinary sample data. */
export function precommitDiff(file: string, name: string): DiffFile | null {
  if (file === fx.F_CLEARING) {
    const head: Hunk = {
      header: "@@ -40,10 +40,13 @@ public ClearingRule resolve(SettleContext ctx)",
      old_start: 40,
      old_len: 10,
      new_start: 40,
      new_len: 13,
      lines: [
        { kind: "ctx", old_no: 40, new_no: 40, text: "public ClearingRule resolve(SettleContext ctx) {" },
        { kind: "ctx", old_no: 41, new_no: 41, text: "    ClearingRule rule = ruleCache.get(ctx.channelCode());" },
        { kind: "ctx", old_no: 42, new_no: 42, text: "    if (rule == null) {" },
        { kind: "del", old_no: 43, new_no: null, text: "        rule = ruleRepo.findDefault();" },
        { kind: "add", old_no: null, new_no: 43, text: "        rule = ruleRepo.findByType(ctx.type());" },
        { kind: "ctx", old_no: 44, new_no: 44, text: "    }" },
        { kind: "del", old_no: 45, new_no: null, text: "    BigDecimal fee = rule.feeRate().multiply(ctx.amount());" },
        { kind: "add", old_no: null, new_no: 45, text: "    BigDecimal rate = rule.feeRate();" },
        { kind: "add", old_no: null, new_no: 46, text: "    BigDecimal fee = rate" },
        { kind: "add", old_no: null, new_no: 47, text: "        .multiply(ctx.amount())" },
        { kind: "add", old_no: null, new_no: 48, text: "        .setScale(2, RoundingMode.HALF_UP);" },
        { kind: "add", old_no: null, new_no: 49, text: '    System.out.println("feeRate=" + rate);' },
        { kind: "ctx", old_no: 46, new_no: 50, text: "    if (ctx.isCrossBorder()) {" },
        { kind: "ctx", old_no: 47, new_no: 51, text: "        fee = fee.add(rule.surcharge());" },
        { kind: "ctx", old_no: 48, new_no: 52, text: "    }" },
      ],
    };
    const more = name === "precommit-many" ? hitDiff(file, CLEARING_TEXT).hunks : [];
    return { path: file, binary: false, too_large: null, added: 8 + more.length, removed: 2, props: [], hunks: [head, ...more] };
  }
  if (file === P_PROPS) return hitDiff(file, [[14, "gateway.secret=sk_" + "live_" + "51HxQk2eZ9v3b0TqLmX79f4a"]]);
  if (file === P_PDF) return { ...fx.diffBinary, path: file };
  if (file === fx.F_REFUND) {
    return hitDiff(file, [[22, '    System.out.println("quota=" + quota);'], [37, '    System.out.println("refund amount=" + amount);'], [51, "    e.printStackTrace();"], [74, '    System.out.println("validated=" + ok);']]);
  }
  if (file === P_NOTIFY) return hitDiff(file, [[19, '    System.out.println("notify batch=" + batchId);'], [41, "    e.printStackTrace();"]]);
  if (file === P_RECON) return hitDiff(file, [[67, "  console.log('reconcile payload:', batchRows);"]]);
  return null;
}
