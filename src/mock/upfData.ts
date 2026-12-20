// Demo data of the update preview (npm run dev:mock, ?scenario=upf-...). Names follow DesignMockups/update-preflight/up-data.js:
// the settlement center's trunk is at r4824, the server is at r4829 (r4825 - r4829), and seven files were changed on both sides.
import type { CommandError, DiffFile, DiffLine, Hunk, Preflight, PreflightFile, RevisionFile, SvnLogEntry, SvnStatus, UpdateChoicesResult } from "../api/types";
import * as fx from "./fixtures";

export const isUpf = (name: string) => name.startsWith("upf-");
const base = (name: string) => name.replace(/-(dark|small)$/, "");

export const BASE = 4824;
export const HEAD = 4829;
const API = "src/modules/settlement/api";
export const F = {
  fee: "src/modules/settlement/fee/SettlementFeeCalculator.java",
  yml: "src/main/resources/application-prod.yml",
  logo: "assets/brand/settle-logo.png",
  ctrl: `${API}/SettlementController.java`,
  prop: "src/modules/settlement",
  pom: "pom.xml",
  legacy: "src/modules/settlement/fee/LegacyFeeRule.java",
} as const;

// ---------- server commits ----------
const c = (revision: number, author: string, date: string, summary: string) => ({ revision, author, date, summary });
const C4829 = c(4829, "周明浩", "2026-12-20T16:31:00", "结算接口迁到 api/v2 目录，旧路径保留转发；settlement 目录忽略 tmp 和 *.log");
const C4828 = c(4828, "高远", "2026-12-20T16:05:00", "品牌主色调整：logo 换成新的蓝色");
const C4827 = c(4827, "陈思琪", "2026-12-20T15:52:00", "手续费改为四舍六入五成双，费率按商户等级取；升级到 Java 21；LegacyFeeRule 标记为过时");
const C4826 = c(4826, "赵文静", "2026-12-20T11:20:00", "生产环境批量大小调到 800");
const C4825 = c(4825, "陈思琪", "2026-12-20T09:40:00", "补充结算单导出的空值处理");
const PATHS: Record<number, [string, string][]> = {
  4829: [["A", `${API}/v2/SettlementController.java`], ["D", F.ctrl], ["A", `${API}/LegacySettleForward.java`], ["M", F.prop]],
  4828: [["M", F.logo], ["M", "assets/brand/settle-logo.svg"]],
  4827: [["M", F.fee], ["M", F.pom], ["M", F.legacy]],
  4826: [["M", F.yml]],
  4825: [["M", "src/modules/settlement/export/SettlementExporter.java"]],
};
export const incomingLog: SvnLogEntry[] = [C4829, C4828, C4827, C4826, C4825].map((x) => ({
  revision: x.revision,
  author: x.author,
  date: x.date,
  message: x.summary,
  changed_paths: PATHS[x.revision].map(([action, p]) => ({ path: `/commerce/settlement/trunk/${p}`, action, kind: "file" })),
}));
export const revisionFiles = (rev: number): RevisionFile[] | null => (PATHS[rev] ? PATHS[rev].map(([action, path]) => ({ path, action, kind: "file" })) : null);

// ---------- the seven files ----------
const file = (over: Partial<PreflightFile> & Pick<PreflightFile, "path" | "hint">): PreflightFile => ({
  local_status: "modified",
  server_action: "modified",
  local_added: null,
  local_removed: null,
  binary: false,
  tree: false,
  overlap: true,
  incoming: [],
  incoming_total: 0,
  choices: ["local", "server", "later"],
  ...over,
});
const FILES: PreflightFile[] = [
  file({ path: F.fee, hint: "text", local_added: 12, local_removed: 6, incoming: [C4827], incoming_total: 1 }),
  file({ path: F.yml, hint: "text", local_added: 2, local_removed: 1, incoming: [C4826], incoming_total: 1 }),
  file({ path: F.logo, hint: "binary", binary: true, incoming: [C4828], incoming_total: 1 }),
  file({ path: F.ctrl, hint: "local_edit_server_delete", tree: true, server_action: "deleted", local_added: 3, local_removed: 2, incoming: [C4829], incoming_total: 1 }),
  file({ path: F.prop, hint: "property", local_status: "property", server_action: "property", incoming: [C4829], incoming_total: 1 }),
  file({ path: F.legacy, hint: "local_delete_server_edit", tree: true, local_status: "deleted", incoming: [C4827], incoming_total: 1 }),
  file({ path: F.pom, hint: "text", overlap: false, local_added: 1, local_removed: 1, incoming: [C4827], incoming_total: 1 }),
];
export const preflightOf = (scenario: string): Preflight => {
  const n = base(scenario);
  const files = n === "upf-none" || n === "upf-none-manual" ? [] : FILES;
  return {
    target: HEAD,
    base: BASE,
    files: files.map((f) => ({ ...f })),
    other_incoming: n === "upf-none" || n === "upf-none-manual" ? 2 : 2,
    old_conflicts: n === "upf-sheet-oldconf" ? { count: 2, paths: ["src/modules/settlement/fee/table/FeeRateTable.java", "docs/渠道费率说明.md"] } : { count: 0, paths: [] },
  };
};

// ---------- the diffs behind the rows ----------
function hunk(oldStart: number, newStart: number, lines: string[]): Hunk {
  let o = oldStart;
  let n = newStart;
  const out: DiffLine[] = lines.map((l) => {
    const t = l.slice(1);
    if (l[0] === "-") return { kind: "del", old_no: o++, new_no: null, text: t };
    if (l[0] === "+") return { kind: "add", old_no: null, new_no: n++, text: t };
    return { kind: "ctx", old_no: o++, new_no: n++, text: t };
  });
  return { header: `@@ -${oldStart},${o - oldStart} +${newStart},${n - newStart} @@`, old_start: oldStart, old_len: o - oldStart, new_start: newStart, new_len: n - newStart, lines: out };
}
const diff = (path: string, hunks: Hunk[], over: Partial<DiffFile> = {}): DiffFile => ({
  path,
  binary: false,
  too_large: null,
  added: hunks.reduce((s, h) => s + h.lines.filter((l) => l.kind === "add").length, 0),
  removed: hunks.reduce((s, h) => s + h.lines.filter((l) => l.kind === "del").length, 0),
  hunks,
  props: [],
  ...over,
});
const DIFFS: Record<string, { local?: DiffFile; server?: DiffFile }> = {
  [F.fee]: {
    local: diff(F.fee, [
      hunk(22, 22, [
        " public BigDecimal calculateFee(SettlementOrder order) {",
        "     BigDecimal amount = order.getPayableAmount();",
        "-    BigDecimal rate = feeRateTable.getRate(order.getChannel());",
        "+    ChannelFeeTier tier = tierResolver.resolve(order.getChannel(), amount);",
        "+    BigDecimal rate = tier.getRate();",
        "     if (amount.compareTo(BigDecimal.ZERO) <= 0) {",
        "         return BigDecimal.ZERO;",
        "     }",
        "-    BigDecimal fee = amount.multiply(rate).setScale(2, RoundingMode.HALF_UP);",
        "+    BigDecimal fee = amount.multiply(rate).setScale(2, RoundingMode.HALF_EVEN);",
        '+    System.out.println("fee debug " + order.getId() + " " + fee);',
        "+    fee = fee.max(tier.getMinFee()).min(tier.getMaxFee());",
      ]),
    ]),
    server: diff(F.fee, [
      hunk(20, 20, [
        " public BigDecimal calculateFee(SettlementOrder order) {",
        "     BigDecimal amount = order.getPayableAmount();",
        "-    BigDecimal rate = feeRateTable.getRate(order.getChannel());",
        "+    BigDecimal rate = feeRateTable.getRate(order.getChannel(), order.getMerchantLevel());",
        "     if (amount.compareTo(BigDecimal.ZERO) <= 0) {",
        "         return BigDecimal.ZERO;",
        "     }",
        "-    BigDecimal fee = amount.multiply(rate).setScale(2, RoundingMode.HALF_UP);",
        "+    BigDecimal fee = amount.multiply(rate).setScale(2, RoundingMode.HALF_EVEN);",
      ]),
    ]),
  },
  [F.yml]: {
    local: diff(F.yml, [hunk(22, 22, ["   access-key-id: YH-SETTLE-PROD", "+  access-key-secret: 9fQk2LmZ7xRwP4tN8vBcHs3e", "-  retry: 2", "+  retry: 3", "   batch-size: 500"])]),
    server: diff(F.yml, [hunk(22, 22, ["   access-key-id: YH-SETTLE-PROD", "   retry: 2", "-  batch-size: 500", "+  batch-size: 800"])]),
  },
  [F.logo]: {
    local: diff(F.logo, [], { binary: true, size: 171 * 1024, base_size: 186 * 1024 }),
    server: diff(F.logo, [], { binary: true, size: 179 * 1024, base_size: 186 * 1024 }),
  },
  [F.ctrl]: {
    local: diff(F.ctrl, [hunk(18, 18, ["     @GetMapping(\"/{id}\")", "-    public SettlementDTO get(@PathVariable Long id) {", "+    public SettlementDTO get(@PathVariable Long id, @RequestParam(defaultValue = \"false\") boolean detail) {", "         return service.find(id);", "     }"])]),
    server: diff(F.ctrl, [hunk(1, 0, ["-package com.yunhe.settlement.api;", "-", "-@RestController", "-@RequestMapping(\"/settlement\")", "-public class SettlementController {"])]),
  },
  [F.prop]: {
    local: diff(F.prop, [], { props: [{ name: "svn:ignore", action: "modified", old: "target\n*.iml", new: "target\n*.iml\nlogs\n*.log" }] }),
    server: diff(F.prop, [], { props: [{ name: "svn:ignore", action: "modified", old: "target\n*.iml", new: "target\n*.iml\ntmp\n*.log" }] }),
  },
  [F.legacy]: {
    server: diff(F.legacy, [hunk(6, 6, ["/** 旧版固定费率，只给 2025 年以前的历史订单重算用 */", "+@Deprecated(since = \"2.6\", forRemoval = true)", "+// 新代码请用 ChannelFeeTier", " public final class LegacyFeeRule {", "     public static final BigDecimal RATE = new BigDecimal(\"0.0060\");"])]),
  },
  [F.pom]: {
    local: diff(F.pom, [hunk(14, 14, ["     <properties>", "-        <java.version>17</java.version>", "+        <java.version>21</java.version>", "         <spring-boot.version>3.2.12</spring-boot.version>"])]),
    server: diff(F.pom, [hunk(14, 14, ["     <properties>", "-        <java.version>17</java.version>", "+        <java.version>21</java.version>", "         <spring-boot.version>3.2.12</spring-boot.version>"])]),
  },
};
export function preflightDiff(path: string, side: string): DiffFile {
  const d = DIFFS[path]?.[side === "local" ? "local" : "server"];
  return d ? JSON.parse(JSON.stringify(d)) : diff(path, []);
}

// ---------- the working copy ----------
const st = (path: string, status: string, over: Partial<SvnStatus> = {}): SvnStatus => ({ path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [], ...over });
export function upfStatus(): SvnStatus[] {
  return [
    st(F.fee, "modified"),
    st(F.yml, "modified"),
    st(F.logo, "modified", { size: 171 * 1024 }),
    st(F.ctrl, "modified"),
    st(F.prop, "normal", { prop_status: "modified", kind: "dir" }),
    st(F.pom, "modified"),
    st(F.legacy, "missing"),
    st(fx.F_CLEARING, "modified"),
    st(fx.F_REFUND, "added"),
    st(fx.F_UNTRACKED, "unversioned"),
  ];
}

// ---------- update with choices ----------
export interface UpfState {
  status: SvnStatus[];
  revision: number;
  incoming: number;
}
/** What the backend would do: "local" keeps the file, "server" takes the server's, "later" conflicts when the file was a possible conflict. */
export function applyChoices(state: UpfState, choices: Record<string, string>, scenario: string): UpdateChoicesResult {
  const sc = base(scenario);
  const kept: string[] = [];
  const took: string[] = [];
  const still: string[] = [];
  const notes: { path: string; message: string }[] = [];
  let plain = 0;
  for (const f of FILES) {
    const ch = choices[f.path] ?? "later";
    if (ch === "local") {
      kept.push(f.path);
      if (sc === "upf-result-note" && f.path === F.ctrl) {
        kept.pop();
        still.push(f.path);
        notes.push({ path: f.path, message: "svn 不能自动采用本地版本，冲突保留，请在冲突界面处理" });
      }
    } else if (ch === "server") took.push(f.path);
    else if (f.overlap) still.push(f.path);
    else plain++;
  }
  plain += 2;
  const gone = new Set(took);
  state.status = state.status
    .filter((x) => !gone.has(x.path))
    .map((x) => (still.includes(x.path) ? { ...x, status: "conflicted", status_code: "conflicted", conflict_kind: "text" as const, conflict_kinds: ["text" as const], conflict_files: [`${x.path}.mine`, `${x.path}.r${BASE}`, `${x.path}.r${HEAD}`] } : x));
  state.revision = HEAD;
  state.incoming = 0;
  return { revision: HEAD, changed: 9, kept_local: kept, took_server: took, still_conflicted: still, plain_updated: plain, trashed: took.filter((p) => p !== F.prop && p !== F.legacy).length, notes };
}

export const keptList = (scenario: string): string[] => (["upf-commit-kept", "upf-commit-kept-dark", "upf-commit-kept-small"].includes(scenario) ? [F.fee, F.logo, F.pom] : []);

export const upfErr = (message: string): CommandError => ({ kind: "other", code: null, message });
