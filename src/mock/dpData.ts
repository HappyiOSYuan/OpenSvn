// Demo data of the diff tools (npm run dev:mock): files with real line diffs so that "ignore whitespace", "revert one place",
// patches and the external tools all work on something. Scenario names start with dp-.
import type { ChangeGroup, CommandError, DiffFile, DiffLine, DiffOptions, ExtTool, ExtToolsReport, Hunk, PatchApplied, PatchCreated, PatchFilePreview, PatchPreview, SvnStatus } from "../api/types";
import * as cfd from "./conflictData";
import * as fx from "./fixtures";
import * as snapData from "./snapshotData";

const SVC = "src/modules/settlement/service";
export const F_FEE = `${SVC}/SettlementFeeCalculator.java`;
export const F_CTRL = "src/modules/settlement/web/SettlementController.java";
export const F_RULE = `${SVC}/ClearingRuleService.java`;
export const F_POM = "pom.xml";
export const F_YML = "src/main/resources/application-prod.yml";
export const F_TABLE = `${SVC}/FeeRateTable.java`;
export const F_RETRY = `${SVC}/RefundRetryPolicy.java`;
export const F_PNG = fx.F_PNG;

interface Line {
  t: string;
  cr?: boolean;
}
interface DpFile {
  base: Line[];
  work: Line[];
}
type Op = { k: "ctx" | "del" | "add"; a?: number; b?: number };

const L = (t: string, cr = false): Line => ({ t, cr });
const lines = (s: string, cr = false) => s.split("\n").map((t) => L(t, cr));

const FEE_BASE = `package com.yunhe.settlement.service;

import java.math.BigDecimal;
import java.math.RoundingMode;
import java.util.List;

/** 结算手续费计算：按渠道费率表取费率，再按金额分档。 */
public class SettlementFeeCalculator {
    private final FeeRateTable rateTable;
    private final AuditLogger auditLogger;

    public SettlementFeeCalculator(FeeRateTable rateTable, AuditLogger auditLogger) {
        this.rateTable = rateTable;
        this.auditLogger = auditLogger;
    }

    public BigDecimal calculate(SettleContext ctx) {
        FeeRate rate = rateTable.lookup(ctx.channelCode());
        BigDecimal amount = ctx.amount();
        BigDecimal fee = amount.multiply(rate.ratio());
        if (fee.compareTo(rate.minFee()) < 0) {
            fee = rate.minFee();
        }
        // TODO: 跨境附加费
        if (ctx.isCrossBorder()) {
            fee = fee.add(rate.crossBorderSurcharge());
        }
        auditLogger.record(ctx.batchNo(), fee);
        return fee;
    }

    public List<BigDecimal> calculateAll(List<SettleContext> list) {
        List<BigDecimal> out = new java.util.ArrayList<>();
        for (SettleContext ctx : list) {
            out.add(calculate(ctx));
        }
        return out;
    }

    public BigDecimal tierDiscount(BigDecimal fee, int monthlyCount) {
        if (monthlyCount > 10000) {
            return fee.multiply(new BigDecimal("0.8"));
        }
        if (monthlyCount > 1000) {
            return fee.multiply(new BigDecimal("0.9"));
        }
        return fee;
    }

    public boolean isFree(SettleContext ctx) {
        return ctx.amount().compareTo(BigDecimal.ZERO) == 0;
    }
}`;

function feeWork(): Line[] {
  const out: Line[] = [];
  for (const l of lines(FEE_BASE)) {
    if (l.t === "        BigDecimal amount = ctx.amount();") {
      out.push(l, L('        System.out.println("fee debug: " + amount);'));
    } else if (l.t === "        BigDecimal fee = amount.multiply(rate.ratio());") {
      out.push(L("        BigDecimal fee = amount.multiply(rate.ratio()).setScale(2, RoundingMode.HALF_UP);"));
    } else if (l.t === "            fee = rate.minFee();") {
      out.push(L("            fee = rate.minFee().max(BigDecimal.ONE);"));
    } else if (l.t === "        // TODO: 跨境附加费") {
      // deleted
    } else if (l.t === "        return fee;") {
      out.push(L("        return fee.stripTrailingZeros();"));
    } else if (l.t === "        if (monthlyCount > 1000) {") {
      out.push(L("        if (monthlyCount > 2000) {"));
    } else out.push(l);
  }
  return out;
}

const CTRL_BASE = `package com.yunhe.settlement.web;

import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping("/settle")
public class SettlementController {
\tprivate final SettlementService service;

\tpublic SettlementController(SettlementService service) {
\t\tthis.service = service;
\t}

\t@PostMapping("/batch")
\tpublic ApiResult<BatchResult> run(@RequestBody BatchRequest req) {
\t\tvalidate(req);
\t\tBatchResult result = service.runBatch(req.batchNo());
\t\tif (result.failed() > 0) {
\t\t\tlog.warn("batch {} failed {}", req.batchNo(), result.failed());
\t\t}
\t\treturn ApiResult.ok(result);
\t}

\t@GetMapping("/status/{batchNo}")
\tpublic ApiResult<BatchStatus> status(@PathVariable String batchNo) {
\t\treturn ApiResult.ok(service.status(batchNo));
\t}

\tprivate void validate(BatchRequest req) {
\t\tif (req.batchNo() == null) {
\t\t\tthrow new IllegalArgumentException("batchNo");
\t\t}
\t}
}`;
function ctrlWork(): Line[] {
  const out: Line[] = [];
  let inRun = false;
  for (const l of lines(CTRL_BASE)) {
    if (l.t.includes("public ApiResult<BatchResult> run")) inRun = true;
    if (l.t.includes('@GetMapping("/status')) inRun = false;
    let t = inRun ? l.t.replace(/^\t+/g, (m) => "    ".repeat(m.length)) : l.t;
    if (l.t.includes("BatchResult result = service.runBatch")) t = t.replace("runBatch(req.batchNo())", "runBatch(req.batchNo(), req.operator())");
    if (l.t.includes('log.warn("batch {} failed {}"')) t = t.replace('"batch {} failed {}", req.batchNo(), result.failed()', '"batch {} failed {} by {}", req.batchNo(), result.failed(), req.operator()');
    out.push(L(t));
    if (l.t.includes("validate(req);") && inRun) out.push(L("        audit.record(req.operator(), req.batchNo());"));
  }
  return out;
}

const RULE_BASE = `package com.yunhe.settlement.service;

public class ClearingRuleService {
    private final RuleRepo ruleRepo;
    private final RuleCache ruleCache;

    public ClearingRule resolve(SettleContext ctx) {
        ClearingRule rule = ruleCache.get(ctx.channelCode());
        if (rule == null) {
            rule = ruleRepo.findDefault();
        }
        return rule;
    }

    public void evict(String channelCode) {
        ruleCache.remove(channelCode);
    }
}`;
function ruleWork(): Line[] {
  return lines(RULE_BASE).map((l) => {
    if (l.t.includes("ClearingRule rule = ruleCache")) return L(l.t + "  ");
    if (l.t === "            rule = ruleRepo.findDefault();") return L("          rule = ruleRepo.findDefault();");
    if (l.t === "        return rule;") return L("        return rule; ");
    return l;
  });
}

function pomBase(): Line[] {
  const out: string[] = ['<?xml version="1.0" encoding="UTF-8"?>', '<project xmlns="http://maven.apache.org/POM/4.0.0">', "  <modelVersion>4.0.0</modelVersion>", "  <groupId>com.yunhe</groupId>", "  <artifactId>settle-center</artifactId>", "  <version>3.9.0</version>", "  <properties>", "    <java.version>11</java.version>"];
  for (let i = 0; i < 70; i++) out.push(`    <!-- dependency ${i + 1} -->`);
  out.push("  </properties>", "</project>");
  return out.map((t) => L(t, true));
}
function pomWork(): Line[] {
  return pomBase().map((l) => (l.t.includes("<java.version>") ? L("    <java.version>17</java.version>") : L(l.t, false)));
}

const YML_BASE = `spring:
  application:
    name: settle-center
  datasource:
    url: jdbc:mysql://db-prod:3306/settle
    username: settle
server:
  port: 8080
settle:
  batch:
    size: 500
    retry: 2
  notify:
    channel: wecom
    timeout: 3000
  oss:
    endpoint: oss-cn-hangzhou.aliyuncs.com
    bucket: yunhe-settle
    access-key-id: LTAI5tFq3xK
    access-key-secret: 8Hq2mZt9VbLw4PcR7yNaXe1Sd6GfJk
  report:
    enabled: true`;
function ymlWork(): Line[] {
  return lines(YML_BASE).map((l) => {
    if (l.t === "    retry: 2") return L("    retry: 3");
    if (l.t.includes("access-key-secret")) return L("    access-key-secret: 3Rt7nZq1WsEx8LmB5vKcYh2Pd9UgAf");
    return l;
  });
}

let files = new Map<string, DpFile>();
/** Snapshots taken by this mock: id -> the files as they were. */
const saved = new Map<string, { files: Record<string, Line[]>; status: SvnStatus[] }>();
/** What the mock patch applied: id -> what to remove again. */
const patched = new Map<string, { added: string[]; rejects: string[]; touched: string[] }>();

export function dpReset(scenario: string) {
  files = new Map();
  saved.clear();
  patched.clear();
  files.set(F_FEE, { base: lines(FEE_BASE), work: feeWork() });
  files.set(F_CTRL, { base: lines(CTRL_BASE), work: ctrlWork() });
  files.set(F_RULE, { base: lines(RULE_BASE), work: ruleWork() });
  files.set(F_POM, { base: pomBase(), work: pomWork() });
  files.set(F_YML, { base: lines(YML_BASE), work: ymlWork() });
  if (scenario.startsWith("dp-hk-last")) {
    // one place only
    const f = files.get(F_FEE)!;
    f.work = f.base.map((l) => (l.t === "        return fee;" ? L("        return fee.stripTrailingZeros();") : l));
  }
}

export const isDp = (n: string) => n.startsWith("dp-");

/** Status entries of the diff-tools working copy (what the workspace lists). */
export function dpStatus(scenario: string): SvnStatus[] {
  const st = (path: string, status: string): SvnStatus => ({ path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: status === "conflicted" ? [`${path}.mine`, `${path}.r4820`, `${path}.r4821`] : [] });
  const out = [st(F_FEE, "modified"), st(F_CTRL, "modified"), st(F_RULE, "modified"), st(F_POM, "modified"), st(F_YML, "modified"), st(F_PNG, "modified")];
  if (scenario.startsWith("dp-cf")) return cfd.conflictStatus([]);
  if (scenario === "dp-hk-last") return [out[0], out[1]];
  return out;
}

// ---------------------------------------------------------------- diff

const norm = (l: Line, o: DiffOptions | null) => {
  let t = l.t;
  if (o?.ignore_space) t = t.replace(/\s+/g, "");
  return o?.ignore_eol || o?.ignore_space ? t : t + (l.cr ? "\r" : "");
};

function lcs(a: Line[], b: Line[], o: DiffOptions | null): Op[] {
  const n = a.length;
  const m = b.length;
  const ka = a.map((l) => norm(l, o));
  const kb = b.map((l) => norm(l, o));
  const dp: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) dp[i][j] = ka[i] === kb[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const ops: Op[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (ka[i] === kb[j]) ops.push({ k: "ctx", a: i, b: j }), i++, j++;
    else if (dp[i + 1][j] >= dp[i][j + 1]) ops.push({ k: "del", a: i }), i++;
    else ops.push({ k: "add", b: j }), j++;
  }
  while (i < n) ops.push({ k: "del", a: i++ });
  while (j < m) ops.push({ k: "add", b: j++ });
  return ops;
}

export const fingerprintOf = (f: DpFile) => `fp${f.work.map((l) => l.t + (l.cr ? "\r" : "")).join("\n").length}-${f.work.reduce((h, l) => (h * 31 + l.t.length + (l.cr ? 7 : 0)) % 1000003, 7)}`;

function build(path: string, f: DpFile, o: DiffOptions | null): DiffFile {
  const ops = lcs(f.base, f.work, o);
  const changed: number[] = [];
  ops.forEach((op, i) => op.k !== "ctx" && changed.push(i));
  // hunks: 3 lines of context, merged when the gap is at most 6
  const ranges: [number, number][] = [];
  for (const c of changed) {
    const last = ranges[ranges.length - 1];
    if (last && c - last[1] <= 7) last[1] = c;
    else ranges.push([c, c]);
  }
  let added = 0;
  let removed = 0;
  const hunks: Hunk[] = ranges.map(([s, e]) => {
    const from = Math.max(0, s - 3);
    const to = Math.min(ops.length - 1, e + 3);
    const ls: DiffLine[] = [];
    let ol = 0;
    let nl = 0;
    let os = 0;
    let ns = 0;
    for (let i = from; i <= to; i++) {
      const op = ops[i];
      if (op.k === "ctx") {
        const w = f.work[op.b!];
        if (!os) (os = op.a! + 1), (ns = op.b! + 1);
        ls.push({ kind: "ctx", old_no: op.a! + 1, new_no: op.b! + 1, text: w.t, ...(w.cr ? { cr: true } : {}) });
        ol++;
        nl++;
      } else if (op.k === "del") {
        const b = f.base[op.a!];
        if (!os) (os = op.a! + 1), (ns = (ops.slice(0, i).filter((x) => x.b !== undefined).length || 0) + 1);
        ls.push({ kind: "del", old_no: op.a! + 1, new_no: null, text: b.t, ...(b.cr ? { cr: true } : {}) });
        ol++;
        removed++;
      } else {
        const w = f.work[op.b!];
        if (!os) (os = ops.slice(0, i).filter((x) => x.a !== undefined).length + 1), (ns = op.b! + 1);
        ls.push({ kind: "add", old_no: null, new_no: op.b! + 1, text: w.t, ...(w.cr ? { cr: true } : {}) });
        nl++;
        added++;
      }
    }
    return { header: `@@ -${os},${ol} +${ns},${nl} @@`, old_start: os, old_len: ol, new_start: ns, new_len: nl, lines: ls };
  });
  // places: runs of changed ops
  const changes: ChangeGroup[] = [];
  let oldPos = 0;
  let newPos = 0;
  let cur: ChangeGroup | null = null;
  for (const op of ops) {
    if (op.k === "ctx") {
      if (cur) changes.push(cur), (cur = null);
      oldPos++;
      newPos++;
      continue;
    }
    if (!cur) cur = { old_start: oldPos + 1, old_count: 0, new_start: newPos + 1, new_count: 0 };
    if (op.k === "del") (cur.old_count++, oldPos++);
    else (cur.new_count++, newPos++);
  }
  if (cur) changes.push(cur);
  return { path, binary: false, too_large: null, added, removed, hunks, props: [], changes, fingerprint: fingerprintOf(f) };
}

export function dpDiff(path: string, options: DiffOptions | null): DiffFile | null {
  const f = files.get(path);
  if (!f) return null;
  const on = !!options && (options.ignore_space || options.ignore_eol);
  const plain = build(path, f, null);
  if (!on) {
    // a file that is only line ends
    const pairs = countEolPairs(plain);
    const total = plain.added + plain.removed;
    return { ...plain, eol_mostly: total > 0 && pairs * 2 >= total * 0.9 && pairs > 0 ? true : undefined };
  }
  const shown = build(path, f, options);
  const hidden = plain.added + plain.removed - (shown.added + shown.removed);
  return { ...shown, hidden_lines: hidden, whitespace_only: plain.added + plain.removed > 0 && shown.added + shown.removed === 0 ? true : undefined };
}

function countEolPairs(d: DiffFile): number {
  let pairs = 0;
  for (const h of d.hunks) {
    const dels = h.lines.filter((l) => l.kind === "del");
    const adds = h.lines.filter((l) => l.kind === "add");
    const used = new Set<number>();
    for (const x of dels) {
      const k = adds.findIndex((a, i) => !used.has(i) && a.text === x.text && !!a.cr !== !!x.cr);
      if (k >= 0) (used.add(k), pairs++);
    }
  }
  return pairs;
}

const unchanged = (p: string) => {
  const d = dpDiff(p, null);
  return !d || d.hunks.length === 0;
};

// ---------------------------------------------------------------- env

export interface DpEnv {
  scenario: string;
  status: SvnStatus[];
  snapshots: snapData.MockSnapshot[];
  revision: number;
  emit: (event: string, payload: unknown) => void;
  err: (kind: CommandError["kind"], message: string) => CommandError;
  sleep: (ms: number) => Promise<unknown>;
  never: () => Promise<never>;
}

const NAME = (p: string) => p.split("/").pop() ?? p;

function statusEntry(path: string): SvnStatus {
  return { path, status: "modified", status_code: "modified", prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] };
}

// ---------------------------------------------------------------- patch text

function patchText(paths: string[], git: boolean): { text: string; added: number; removed: number } {
  let text = "";
  let added = 0;
  let removed = 0;
  for (const p of paths) {
    const d = dpDiff(p, null);
    if (!d) continue;
    added += d.added;
    removed += d.removed;
    text += `Index: ${p}\n===================================================================\n`;
    if (git) text += `diff --git a/${p} b/${p}\n`;
    text += `--- ${p}\t(revision 4821)\n+++ ${p}\t(working copy)\n`;
    for (const h of d.hunks) {
      text += `${h.header}\n`;
      for (const l of h.lines) text += `${l.kind === "add" ? "+" : l.kind === "del" ? "-" : " "}${l.text}\n`;
    }
  }
  return { text, added, removed };
}

// ---------------------------------------------------------------- patch fixtures

function fileOf(path: string, kind: PatchFilePreview["kind"], o: Partial<PatchFilePreview> = {}): PatchFilePreview {
  return {
    path,
    patch_path: path,
    kind,
    action: kind === "add" ? "add" : kind === "delete" ? "delete" : "update",
    hunks: 3,
    rejected: 0,
    already_applied: 0,
    offsets: [],
    fuzzy: [],
    rejected_hunks: [],
    added_lines: 6,
    removed_lines: 2,
    local_changes: false,
    missing: false,
    ...o,
  };
}

const HOTFIX = (variant: string): PatchFilePreview[] => {
  const pre = variant === "strip" ? "settle-center/trunk/" : "";
  const mk = (p: string, kind: PatchFilePreview["kind"], o: Partial<PatchFilePreview> = {}) => fileOf(p, kind, { patch_path: pre + p, ...o });
  return [
    mk(F_FEE, "modify", { hunks: 2, offsets: [{ header: "@@ -42,6 +42,8 @@", offset: 4 }], local_changes: true, added_lines: 5, removed_lines: 1 }),
    mk(F_TABLE, "add", { hunks: 1, added_lines: 46, removed_lines: 0 }),
    mk(F_YML, "modify", {
      hunks: 1,
      rejected: 1,
      action: "conflict",
      local_changes: true,
      added_lines: 1,
      removed_lines: 1,
      rejected_hunks: [{ header: "@@ -24,3 +24,3 @@", old_start: 24, lines: [" settle:", "   batch:", "-    retry: 2", "+    retry: 5"] }],
    }),
    mk(F_RETRY, "modify", { hunks: 3, added_lines: 9, removed_lines: 3 }),
  ];
};

export function dpPatchPreview(file: string, strip: number | null, reverse: boolean, scenario: string): PatchPreview {
  const name = NAME(file);
  if (/release-notes|\.txt$|\.docx$/.test(name)) return { is_patch: false, reverse, strip: 0, auto_strip: false, strips: [], files: [], applicable: 0, missing: 0, rejected_hunks: 0, local_change_files: 0, added_dirs: [], notes: [], raw: "svn: E720001: 没有找到差异内容", command: `svn patch --dry-run ${file}` };
  const stripVariant = /strip/.test(name) || scenario.startsWith("dp-pt-strip");
  const auto = strip == null;
  const level = strip ?? (stripVariant ? 2 : 0);
  let fl = HOTFIX(stripVariant ? "strip" : "").map((f) => ({ ...f }));
  const needs = stripVariant ? 2 : 0;
  const found = level === needs;
  if (!found) fl = fl.map((f) => ({ ...f, missing: true, action: "missing" as const, hunks: 0, added_lines: 0, removed_lines: 0, rejected: 0, rejected_hunks: [], offsets: [], local_changes: false }));
  else fl = fl.map((f) => ({ ...f, path: f.path }));
  if (reverse && found) fl = fl.map((f) => ({ ...f, kind: f.kind === "add" ? ("delete" as const) : f.kind === "delete" ? ("add" as const) : f.kind, action: f.kind === "add" ? ("delete" as const) : f.action, rejected: 0, rejected_hunks: [], local_changes: false }));
  const rej = fl.reduce((n, f) => n + f.rejected, 0);
  const miss = fl.filter((f) => f.missing).length;
  const applicable = fl.filter((f) => !f.missing && f.rejected < f.hunks).length;
  const flag = [level ? `--strip ${level}` : "", reverse ? "--reverse-diff" : ""].filter(Boolean).join(" ");
  return {
    is_patch: true,
    reverse,
    strip: level,
    auto_strip: auto && stripVariant,
    strips: [0, 1, 2].map((s) => ({ strip: s, found: s === needs ? 4 : 0, missing: s === needs ? 0 : 4 })),
    files: fl,
    applicable,
    missing: miss,
    rejected_hunks: rej,
    local_change_files: fl.filter((f) => f.local_changes).length,
    added_dirs: [],
    notes: [],
    raw: fl.map((f) => `${f.action === "add" ? "A" : f.action === "conflict" ? "C" : "U"}    ${f.path}`).join("\n"),
    command: `svn patch --dry-run ${flag ? flag + " " : ""}${name}`.replace("  ", " "),
  };
}

// ---------------------------------------------------------------- external tools

const TOOLS = (none: boolean): ExtTool[] => {
  const t = (id: ExtTool["id"], name: string, found: boolean, path: string, diff: string, merge: string | null, note: string | null = null): ExtTool => ({ id, name, found: found && !none, path: found && !none ? path : null, can_diff: true, can_merge: merge != null, diff_command: diff, merge_command: merge, note });
  return [
    t("kaleidoscope", "Kaleidoscope", true, "/usr/local/bin/ksdiff", 'ksdiff --label "$LEFT_TITLE" --label "$RIGHT_TITLE" "$LEFT" "$RIGHT"', 'ksdiff --merge --output "$MERGED" --base "$BASE" "$MINE" "$THEIRS"'),
    t("filemerge", "FileMerge", true, "/usr/bin/opendiff", 'opendiff "$LEFT" "$RIGHT"', 'opendiff "$MINE" "$THEIRS" -ancestor "$BASE" -merge "$MERGED"', "随 Xcode 安装"),
    t("vscode", "Visual Studio Code", true, "/usr/local/bin/code", 'code --wait --diff "$LEFT" "$RIGHT"', 'code --wait --merge "$MINE" "$THEIRS" "$BASE" "$MERGED"'),
    t("bbedit", "BBEdit", true, "/usr/local/bin/bbdiff", 'bbdiff --wait "$LEFT" "$RIGHT"', null),
    t("beyond_compare", "Beyond Compare", false, "", 'bcomp "$LEFT" "$RIGHT"', 'bcomp "$MINE" "$THEIRS" "$BASE" "$MERGED"'),
    t("p4merge", "P4Merge", false, "", 'p4merge "$LEFT" "$RIGHT"', 'p4merge "$BASE" "$THEIRS" "$MINE" "$MERGED"'),
  ];
};
export const dpToolReport = (scenario: string): ExtToolsReport => ({ platform: "macos", tools: TOOLS(scenario === "dp-ex-set-none" || scenario === "dp-ex-none") });

// ---------------------------------------------------------------- handlers

/** Returns undefined for commands this module does not answer. */
export function dpMock(cmd: string, a: Record<string, any>, env: DpEnv): unknown {
  switch (cmd) {
    case "svn_diff": {
      const f = String(a.file);
      if (a.revision != null || !files.has(f)) return undefined;
      return dpDiff(f, a.options ?? null);
    }
    case "svn_revert_hunk": {
      const f = files.get(String(a.target));
      if (!f) throw env.err("other", "不是修改过的文本文件");
      if (a.hunk.fingerprint !== fingerprintOf(f)) throw env.err("stale_diff", `${NAME(a.target)} 在显示差异之后又改过，差异已过期`);
      if (env.scenario === "dp-hk-stale") throw env.err("stale_diff", "stale");
      const place = a.hunk as ChangeGroup;
      const before = f.work.map((l) => ({ ...l }));
      const back = f.base.slice(place.old_start - 1, place.old_start - 1 + place.old_count).map((l) => ({ ...l }));
      f.work.splice(place.new_start - 1, place.new_count, ...back);
      const snap = snapData.newSnapshot("hunk", "还原 1 处改动", [{ path: a.target }]);
      env.snapshots.unshift(snap);
      saved.set(snap.id, { files: { [a.target]: before }, status: [] });
      if (unchanged(a.target)) env.status.splice(0, env.status.length, ...env.status.filter((x) => x.path !== a.target));
      return { snapshot_id: snap.id, fingerprint: fingerprintOf(f) };
    }
    case "snapshot_restore": {
      const s = saved.get(String(a.id));
      if (!s) return undefined;
      const r: { path: string; status: "restored"; message: null }[] = [];
      for (const [p, ls] of Object.entries(s.files)) {
        const f = files.get(p);
        if (f) f.work = ls.map((l) => ({ ...l }));
        if (!env.status.some((x) => x.path === p)) env.status.push(statusEntry(p));
        r.push({ path: p, status: "restored", message: null });
      }
      return { files: r, restored: r.length, kept: 0, failed: 0, cancelled: false, new_snapshot_id: null };
    }
    case "svn_patch_create": {
      const src = a.source as { targets?: string[]; revision?: number; compare?: unknown };
      const wc = !src.revision && !src.compare;
      const all = [F_FEE, F_CTRL, F_RULE, F_POM, F_YML].filter((p) => !unchanged(p));
      const targets = wc ? (src.targets?.length ? src.targets.filter((t) => all.includes(t) || t === F_PNG) : all) : all.slice(0, 3);
      const include = targets.filter((t) => all.includes(t));
      const skipped = [
        ...(targets.includes(F_PNG) || (wc && !src.targets?.length) ? [{ path: F_PNG, reason: "binary" as const, message: "二进制文件写不进补丁，要单独发" }] : []),
        ...(wc && !src.targets?.length && env.scenario !== "dp-sv-plain" ? [{ path: fx.F_CONFLICT, reason: "conflict" as const, message: "有冲突，先解决" }] : []),
      ];
      const t = patchText(include, a.git !== false);
      const secrets = include.includes(F_YML) ? [{ kind: "secret" as const, file: F_YML, line: 23, excerpt: "access-key-secret: 3Rt7…", rule: "access-key-secret" }] : [];
      const r: PatchCreated = {
        text: t.text,
        files: include.map((p) => {
          const d = dpDiff(p, null)!;
          return { path: p, status: "modified" as const, added: d.added, removed: d.removed, props: false };
        }),
        skipped,
        secrets,
        added: t.added,
        removed: t.removed,
        git: a.git !== false,
        command: `svn diff${a.git !== false ? " --git" : ""}${wc ? "" : src.revision ? ` -c ${src.revision}` : " -r 3297:3310"}`,
      };
      return r;
    }
    case "svn_patch_preview": {
      if (env.scenario === "dp-pt-load") return env.never();
      return env.sleep(160).then(() => dpPatchPreview(String(a.patchFile), a.strip ?? null, a.reverse === true, env.scenario));
    }
    case "svn_patch_apply": {
      const pv = dpPatchPreview(String(a.patchFile), a.strip ?? null, a.reverse === true, env.scenario);
      if (!pv.applicable) throw env.err("patch_failed", "一个文件也没能打上");
      return env.sleep(420).then((): PatchApplied => {
        const snap = snapData.newSnapshot("patch", `应用补丁 ${NAME(String(a.patchFile))}`, pv.files.map((f) => ({ path: f.path })));
        env.snapshots.unshift(snap);
        const added: string[] = [];
        const touched: string[] = [];
        for (const f of pv.files) {
          if (f.missing) continue;
          touched.push(f.path);
          if (!env.status.some((x) => x.path === f.path)) {
            env.status.push({ ...statusEntry(f.path), status: f.kind === "add" ? "added" : "modified", status_code: f.kind === "add" ? "added" : "modified" });
            added.push(f.path);
          }
        }
        const rejects = pv.files.filter((f) => f.rejected).map((f) => `${f.path}.svnpatch.rej`);
        patched.set(snap.id, { added, rejects, touched });
        return { snapshot_id: snap.id, files: pv.files, changed: touched.length, rejected_hunks: pv.rejected_hunks, rejects, raw: pv.raw, strip: pv.strip };
      });
    }
    case "svn_patch_undo": {
      const p = patched.get(String(a.snapshotId));
      if (!p) throw env.err("other", "找不到这次补丁");
      env.status.splice(0, env.status.length, ...env.status.filter((x) => !p.added.includes(x.path)));
      return env.sleep(200).then(() => ({ reverted: p.touched, removed: p.rejects, failed: [], files: [], new_snapshot_id: null }));
    }
    case "svn_patch_clean_rejects":
      return { removed: a.files, failed: [] };
    case "ext_tools_detect":
      return dpToolReport(env.scenario);
    case "ext_tool_validate": {
      const c = String(a.command ?? "");
      if (a.kind === "diff" && !(c.includes("$LEFT") && c.includes("$RIGHT"))) throw env.err("invalid_value", "比较命令里要有 $LEFT 和 $RIGHT");
      return null;
    }
    case "ext_tool_try":
      return { tool: "自定义命令", program: String(a.command).split(" ")[0], left: "/tmp/sample-left.txt", right: "/tmp/sample-right.txt" };
    case "ext_tool_diff": {
      if (env.scenario === "dp-ex-fail") throw env.err("tool_not_found", "/usr/local/bin/ksdiff 不在了，可能已经卸载");
      return { tool: a.tool ?? "kaleidoscope", program: "/usr/local/bin/ksdiff", left: "/tmp/left", right: "/tmp/right" };
    }
    case "ext_tool_merge": {
      if (env.scenario === "dp-cf-wait") return env.never();
      const left = env.scenario === "dp-cf-left";
      return env.sleep(env.scenario === "dp-cf-flow" ? 2500 : 300).then(() => ({ tool: "kaleidoscope", exit_code: 0, remaining: left ? 3 : 0, marker_lines: left ? [112, 148, 203] : [], file_changed: true, snapshot_id: null }));
    }
    case "svn_resolve_working": {
      env.status.splice(0, env.status.length, ...env.status.map((x) => (a.files.includes(x.path) ? { ...x, status: "modified", status_code: "modified", conflict_kind: null, conflict_kinds: [], conflict_files: [] } : x)));
      return { trashed: false, snapshot_id: null };
    }
    default:
      return undefined;
  }
}
