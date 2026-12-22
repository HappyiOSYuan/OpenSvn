// Demo data of image comparison, the timeline, the command log, the terminal and quick look
// (npm run dev:mock, ?scenario=ex-...). Names follow DesignMockups/extras/ex-data.js.
import type { TerminalId, CmdLogEntry, CmdLogFilter, CmdLogItem, CommandError, FilePreview, ImageSide, ImageVersions, SvnStatus, TerminalList, TimelineLane, TimelinePoint } from "../api/types";
import * as fx from "./fixtures";

export const isEx = (name: string) => name.startsWith("ex-");
const base = (name: string) => name.replace(/-(dark|small)$/, "");

// ---------- the files of the working copy ----------
export const F_LOGO = "assets/brand/settle-logo.png";
export const F_HEADER = "assets/brand/report-header.png";
export const F_WALLET = "assets/brand/wallet.png";
export const F_SVG = "assets/brand/settle-card.svg";
export const F_PSD = "assets/brand/cover-2027.psd";
export const F_PDF = "docs/渠道费率说明.pdf";
export const F_FEE = "src/modules/settlement/fee/SettlementFeeCalculator.java";
const FEE_DIR = "src/modules/settlement/fee";
const plain = (path: string, status: string): SvnStatus => ({ path, status, status_code: status, prop_status: "none", locked: false, history: false, switched: false, changelist: null, conflict_files: [] });

export function exStatus(): SvnStatus[] {
  return [
    plain(F_FEE, "modified"),
    plain(F_LOGO, "modified"),
    plain(F_HEADER, "modified"),
    plain(F_SVG, "modified"),
    plain(F_PSD, "modified"),
    plain(F_WALLET, "added"),
    plain(F_PDF, "added"),
    plain(`${FEE_DIR}/table/FeeRateTable.java`, "modified"),
    plain(fx.F_MAPPER, "modified"),
  ];
}

// ---------- pictures (drawn as SVG so nothing is shipped) ----------
const b64 = (s: string) => btoa(unescape(encodeURIComponent(s)));
function logo(v: "old" | "new", w = 480, h = 480): string {
  const c1 = "#2a6f97";
  const c2 = "#61a5c2";
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 480 480"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${c2}"/><stop offset="1" stop-color="${c1}"/></linearGradient></defs>
<rect width="480" height="480" rx="96" fill="url(#g)"/><circle cx="240" cy="200" r="104" fill="#fff" fill-opacity=".95"/>
<path d="M170 205h140M240 135v140" stroke="${c1}" stroke-width="26" stroke-linecap="round"/>${v === "new" ? `<circle cx="240" cy="200" r="132" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="10"/>` : ""}
<text x="240" y="400" font-size="58" font-weight="700" text-anchor="middle" fill="#fff" font-family="PingFang SC, Microsoft YaHei, sans-serif">云禾结算</text></svg>`;
}
function banner(v: "old" | "new"): string {
  const w = v === "old" ? 1200 : 1600;
  const h = v === "old" ? 300 : 400;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="#2a6f97"/><stop offset="1" stop-color="#1b8a7a"/></linearGradient></defs>
<rect width="${w}" height="${h}" fill="url(#g)"/><text x="${w * 0.06}" y="${h * 0.55}" font-size="${h * 0.2}" font-weight="700" fill="#fff" font-family="PingFang SC, Microsoft YaHei, sans-serif">渠道对账月报</text>
<text x="${w * 0.06}" y="${h * 0.78}" font-size="${h * 0.08}" fill="#fff" fill-opacity=".8" font-family="PingFang SC, Microsoft YaHei, sans-serif">${v === "old" ? "云禾结算中心" : "云禾结算中心  2027 版"}</text>
<circle cx="${w * 0.88}" cy="${h * 0.5}" r="${h * 0.3}" fill="#fff" fill-opacity=".18"/></svg>`;
}
function wallet(): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="360" height="360" viewBox="0 0 360 360"><rect width="360" height="360" rx="60" fill="#e8a33d"/><rect x="70" y="110" width="220" height="150" rx="26" fill="#fff"/><circle cx="250" cy="185" r="16" fill="#e8a33d"/></svg>`;
}
function card(v: "old" | "new"): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400" viewBox="0 0 640 400"><rect width="640" height="400" rx="36" fill="${v === "old" ? "#273c75" : "#1e5f74"}"/><rect x="48" y="96" width="92" height="68" rx="12" fill="#f5d76e"/><text x="48" y="300" font-size="40" fill="#fff" font-family="monospace">6222 •••• •••• 0318</text><text x="48" y="356" font-size="26" fill="#fff" fill-opacity=".75" font-family="PingFang SC, sans-serif">云禾结算卡</text>${v === "new" ? `<circle cx="540" cy="90" r="30" fill="#fff" fill-opacity=".3"/>` : ""}</svg>`;
}
interface Pic { svg: string; w: number; h: number; format: ImageSide["format"]; size: number }
const side = (p: Pic | null, over: Partial<ImageSide> = {}): ImageSide =>
  p
    ? { present: true, format: p.format, name_format: p.format === "jpeg" ? "png" : p.format, format_mismatch: p.format === "jpeg", size: p.size, width: p.w, height: p.h, previewable: p.format !== "psd", resized: false, shown_width: p.w, shown_height: p.h, mime: p.format === "psd" ? null : "image/svg+xml", base64: p.format === "psd" ? null : b64(p.svg), ...over }
    : { present: false, format: "unknown", name_format: null, format_mismatch: false, size: 0, width: null, height: null, previewable: false, resized: false, shown_width: null, shown_height: null, mime: null, base64: null };
const PICS: Record<string, { old: Pic | null; neu: Pic | null; since: number }> = {
  [F_LOGO.split("/").pop()!]: { old: { svg: logo("old"), w: 480, h: 480, format: "png", size: 203 * 1024 }, neu: { svg: logo("new"), w: 480, h: 480, format: "png", size: 186 * 1024 }, since: 4796 },
  "report-header.png": { old: { svg: banner("old"), w: 1200, h: 300, format: "png", size: 88 * 1024 }, neu: { svg: banner("new"), w: 1600, h: 400, format: "jpeg", size: 142 * 1024 }, since: 4796 },
  "wallet.png": { old: null, neu: { svg: wallet(), w: 360, h: 360, format: "png", size: 22 * 1024 }, since: 99999 },
  "settle-card.svg": { old: { svg: card("old"), w: 640, h: 400, format: "svg", size: 1331 }, neu: { svg: card("new"), w: 640, h: 400, format: "svg", size: 1229 }, since: 4796 },
  "cover-2027.psd": { old: { svg: "", w: 3000, h: 2000, format: "psd", size: 8_400_000 }, neu: { svg: "", w: 3000, h: 2000, format: "psd", size: 8_600_000 }, since: 4796 },
};
type Src = "WORKING" | "BASE" | number | { url: string; rev?: number | null };
const isNew = (s: Src, since: number) => (s === "WORKING" ? true : s === "BASE" ? false : typeof s === "number" ? s >= since : (s.rev ?? 99999) >= 4611);

export function imageVersions(a: Record<string, any>): ImageVersions {
  const name = String(a.target ?? a.path ?? "").split(/[/\\]/).pop() || String(a.left?.url ?? a.right?.url ?? "").split("/").pop() || "";
  const p = PICS[name] ?? PICS["settle-logo.png"];
  const pick = (s: Src) => {
    if (name === "wallet.png") return typeof s === "number" || (typeof s === "object" && s !== null) ? (isNew(s, 4796) ? p.neu : null) : s === "WORKING" ? p.neu : null;
    return isNew(s, p.since) ? p.neu : p.old;
  };
  const l = pick(a.left);
  const r = pick(a.right);
  return { left: side(l), right: side(r), formats_differ: !!l && !!r && l.format !== r.format, name };
}

// ---------- timeline ----------
const NOW0 = Date.parse("2026-12-19T15:44:00");
const when = (md: string) => new Date(Date.now() - (NOW0 - Date.parse(`2026-${md.replace(" ", "T")}:00`))).toISOString();
const dayAgo = (d: number) => new Date(Date.now() - d * 86_400_000).toISOString();
const ROOT = "https://svn.yunhe-tech.cn/repos/settle-center";
type P = [rev: number, md: string, who: string, action: TimelinePoint["action"], msg: string, extra?: Partial<TimelinePoint>];
const TL_FEE_PATH = `/trunk/${F_FEE}`;
const FEE_POINTS: P[] = [
  [4412, "09-03 11:20", "林致远", "add", "结算手续费计算从 SettlementService 拆出来", { path: "/trunk/src/modules/settlement/SettlementFeeCalculator.java" }],
  [4530, "10-15 15:02", "周明浩", "modify", "手续费结果统一保留两位小数，舍入改为 HALF_UP", { path: "/trunk/src/modules/settlement/SettlementFeeCalculator.java" }],
  [4612, "11-14 17:45", "林致远", "modify", "手续费计算支持按渠道取费率", { path: "/trunk/src/modules/settlement/SettlementFeeCalculator.java" }],
  [4702, "12-02 10:31", "陈思琪", "modify", "修复退款订单手续费为负数的问题", { path: "/trunk/src/modules/settlement/SettlementFeeCalculator.java" }],
  [4790, "12-12 16:44", "周明浩", "rename", "新建手续费模块 fee，搬入 SettlementFeeCalculator", { old_path: "/trunk/src/modules/settlement/SettlementFeeCalculator.java" }],
  [4803, "12-15 19:30", "林致远", "modify", "SettlementController 增加批次预结算接口，预结算与正式结算共用手续费计算"],
  [4821, "12-18 18:40", "林致远", "modify", "手续费计算接入渠道阶梯费率（第一步：抽出 FeeRateTable）"],
];
const mkPts = (list: P[], path: string): TimelinePoint[] =>
  list
    .map(([rev, md, who, action, msg, extra]) => ({ rev, author: who, date: when(md), message: msg, action, path, kind: "file" as const, old_path: null, copy_from: null, ...extra }))
    .sort((a, b) => b.rev - a.rev);
function lane(over: Partial<TimelineLane> & { target: string; name: string; repo_path: string; points: TimelinePoint[] }): TimelineLane {
  return { url: `${ROOT}${over.repo_path}`, root: ROOT, kind: "file", renames: [], copies: [], deletions: [], has_more: false, next_before: null, next_path: null, next_peg: null, from_cache: false, cache_stale: false, error: null, ...over };
}
function pomPoints(): TimelinePoint[] {
  const who = ["陈思琪", "许嘉宁", "周明浩", "林致远"];
  const ms = ["升级 spring-boot", "依赖版本收拢到 properties", "加 jacoco 覆盖率插件", "升级 mybatis-plus", "去掉没用的依赖", "升级 lombok", "打包时跳过集成测试"];
  const gaps = [9, 3, 2, 30, 6, 4, 1, 21, 12, 3, 40, 5, 2, 2, 18, 8, 26, 4, 3, 33, 7, 2, 14, 9, 45, 3, 6, 11, 2, 24, 5, 16, 3, 2, 28, 10, 4, 2, 19, 6, 3, 31, 8, 2, 12, 4];
  const out: TimelinePoint[] = [];
  let r = 2210;
  let day = 0;
  gaps.forEach((g, i) => {
    day += g;
    r += 40 + ((i * 17) % 60);
    out.push({ rev: r, author: who[i % 4], date: dayAgo(348 - day + 0.4), message: ms[i % ms.length] + (i % 3 === 0 ? "" : "，顺手整理格式"), action: i === 0 ? "add" : "modify", path: "/trunk/pom.xml", kind: "file", old_path: null, copy_from: null });
  });
  out[out.length - 1] = { ...out[out.length - 1], rev: 4798, author: "陈思琪", date: when("12-15 11:12"), message: "升级 spring-boot 到 3.2.12" };
  return out.reverse();
}
export function timelineLane(target: string | Record<string, any>): TimelineLane {
  const t = typeof target === "string" ? target : (target.path ?? target.url ?? "");
  const url = typeof target === "string" ? "" : String(target.url ?? "");
  if (/release-2\.6/.test(t) || /release-2\.6/.test(url)) {
    return lane({
      target: t, name: "SettlementFeeCalculator.java", repo_path: `/branches/release-2.6/${FEE_DIR}/SettlementFeeCalculator.java`,
      points: [
        ...mkPts([[4817, "12-18 11:06", "许嘉宁", "modify", "release-2.6：退款订单手续费舍入改回 HALF_UP"]], `/branches/release-2.6/${FEE_DIR}/SettlementFeeCalculator.java`),
        { rev: 4806, author: "许嘉宁", date: when("12-16 09:30"), message: "创建分支 release-2.6", action: "copy", path: `/branches/release-2.6/${FEE_DIR}/SettlementFeeCalculator.java`, kind: "file", old_path: TL_FEE_PATH, copy_from: { path: TL_FEE_PATH, rev: 4803 } },
      ],
    });
  }
  if (/OldBatchTaskRunner/.test(t)) {
    const path = "/trunk/src/modules/settlement/batch/OldBatchTaskRunner.java";
    return lane({ target: t, name: "OldBatchTaskRunner.java", repo_path: path, points: mkPts([[4120, "07-08 14:10", "许嘉宁", "add", "结算批处理任务入口"], [4377, "08-26 10:05", "许嘉宁", "modify", "批处理任务加分布式锁，避免两台机器同时跑"], [4655, "11-21 09:48", "陈思琪", "modify", "OldBatchTaskRunner 标记为废弃，新任务走 SettleBatchJob"], [4822, "12-19 09:15", "陈思琪", "delete", "删除旧的 OldBatchTaskRunner，统一走新调度"]], path), deletions: [{ rev: 4822, path }] });
  }
  if (/pom\.xml/.test(t)) return lane({ target: t, name: "pom.xml", repo_path: "/trunk/pom.xml", points: pomPoints() });
  if (/FeeRateTable/.test(t)) return lane({ target: t, name: "FeeRateTable.java", repo_path: `/trunk/${FEE_DIR}/table/FeeRateTable.java`, points: mkPts([[4821, "12-18 18:40", "林致远", "add", "手续费计算接入渠道阶梯费率（第一步：抽出 FeeRateTable）"]], `/trunk/${FEE_DIR}/table/FeeRateTable.java`) });
  if (t === "src/modules/settlement/fee" || t === "." || t === "") {
    const path = t === "." || t === "" ? "/trunk" : `/trunk/${FEE_DIR}`;
    return lane({ target: t, name: t === "." || t === "" ? "settle-center" : "fee", repo_path: path, kind: "dir", points: mkPts([[4790, "12-12 16:44", "周明浩", "add", "新建手续费模块 fee，搬入 SettlementFeeCalculator", { kind: "dir" }], [4803, "12-15 19:30", "林致远", "modify", "SettlementController 增加批次预结算接口，预结算与正式结算共用手续费计算", { kind: "dir" }], [4821, "12-18 18:40", "林致远", "modify", "手续费计算接入渠道阶梯费率（第一步：抽出 FeeRateTable）", { kind: "dir" }]], path) });
  }
  if (/SettlementFeeCalculator|settlement\/fee/.test(t + url)) return lane({ target: t, name: "SettlementFeeCalculator.java", repo_path: TL_FEE_PATH, points: mkPts(FEE_POINTS, TL_FEE_PATH), renames: [{ rev: 4790, old_path: "/trunk/src/modules/settlement/SettlementFeeCalculator.java", new_path: TL_FEE_PATH }] });
  return lane({ target: t, name: t.split("/").pop() || t, repo_path: `/trunk/${t}`, points: [], error: "这个路径在版本库里没有提交过" });
}

// ---------- command log ----------
const NI = "--non-interactive";
interface C { id: number; day: number; hms: string; wc: number | null; sub: string; args: string[]; dur: number | null; res: CmdLogItem["result"]; out?: string[]; err?: string[]; outN?: number; bin?: number; note?: string; why?: string }
const wcPath = (i: number | null) => (i == null ? null : fx.workspaces[i].path);
const CMDS: C[] = [
  { id: 13, day: 0, hms: "15:42:10", wc: 0, sub: "status", args: ["status", "--xml", NI], dur: 210, res: "ok", out: ['<?xml version="1.0" encoding="UTF-8"?>', "<status>", '<target path=".">', '<entry path="src/modules/settlement/fee/SettlementFeeCalculator.java">', '<wc-status item="modified" revision="4824" props="none">', "<commit revision=\"4821\">", "<author>林致远</author>", "…"], outN: 312 },
  { id: 12, day: 0, hms: "15:30:02", wc: 0, sub: "cat", args: ["cat", "-r", "4796", F_LOGO, NI], dur: 120, res: "ok", bin: 186 * 1024 },
  { id: 11, day: 0, hms: "15:12:47", wc: 0, sub: "log", args: ["log", "--xml", "-v", "--use-merge-history", "-r", "HEAD:1", `^/trunk/${F_FEE}`, NI], dur: 12600, res: "ok", out: ['<?xml version="1.0" encoding="UTF-8"?>', "<log>", '<logentry revision="4821">', "<author>林致远</author>", "<date>2026-12-18T10:40:05.118230Z</date>", "…"], outN: 186 },
  { id: 10, day: 0, hms: "14:58:31", wc: 0, sub: "update", args: ["update", "--accept", "postpone", NI], dur: 30000, res: "failed", err: ["svn: E170013: Unable to connect to a repository at URL 'https://svn.yunhe-tech.cn/repos/settle-center/trunk'", "svn: E670008: nodename nor servname provided, or not known"], note: "VPN 掉了，重连后再更新就好了。", why: "没能连接服务器，工作副本没有变化。" },
  { id: 9, day: 0, hms: "14:31:07", wc: 0, sub: "info", args: ["info", "--xml", "--username", "linzhiyuan", "--password", "••••••", "https://svn.yunhe-tech.cn/repos/settle-center/trunk", NI], dur: 640, res: "ok", out: ['<?xml version="1.0" encoding="UTF-8"?>', "<info>", '<entry kind="dir" path="trunk" revision="4826">', "<url>https://svn.yunhe-tech.cn/repos/settle-center/trunk</url>", "…"], outN: 10 },
  { id: 8, day: 0, hms: "11:02:13", wc: null, sub: "list", args: ["list", "--xml", "https://svn.yunhe-tech.cn/repos/settle-center/trunk/src/modules/settlement", NI], dur: 450, res: "ok", out: ['<?xml version="1.0" encoding="UTF-8"?>', "<lists>", "…"], outN: 64 },
  { id: 7, day: 0, hms: "10:15:30", wc: 0, sub: "cleanup", args: ["cleanup", NI], dur: 2100, res: "ok", out: [] },
  { id: 6, day: 0, hms: "09:20:41", wc: 1, sub: "update", args: ["update", "--accept", "postpone", NI], dur: 4200, res: "ok", out: ["Updating '.':", "U    src/main/java/com/yunhe/points/job/PointsExpiryJob.java", "U    src/main/resources/application-release.yml", "Updated to revision 3915."] },
  { id: 5, day: 0, hms: "09:02:55", wc: 2, sub: "info", args: ["info", "--xml", "svn://lin.zy:••••••@10.20.8.14:3690/ops-console", NI], dur: 380, res: "ok", out: ['<?xml version="1.0" encoding="UTF-8"?>', "<info>", "…"], outN: 12 },
  { id: 4, day: 1, hms: "18:40:05", wc: 0, sub: "commit", args: ["commit", "-F", "/tmp/opensvn/msg-1840.txt", "--depth", "empty", F_FEE, `${FEE_DIR}/table/FeeRateTable.java`, NI], dur: 2900, res: "ok", out: [`Sending        ${F_FEE}`, `Adding         ${FEE_DIR}/table/FeeRateTable.java`, "Transmitting file data ..done", "Committing transaction...", "Committed revision 4821."] },
  { id: 3, day: 1, hms: "18:39:40", wc: 0, sub: "diff", args: ["diff", "--xml", "--summarize", NI], dur: 310, res: "ok", out: ['<?xml version="1.0" encoding="UTF-8"?>', "<diff>", "<paths>", "…"], outN: 9 },
  { id: 2, day: 1, hms: "16:12:08", wc: 0, sub: "update", args: ["update", "--accept", "postpone", NI], dur: 6800, res: "cancelled", out: ["Updating '.':", "U    docs/settlement/对账差异处理流程.md"] },
  { id: 1, day: 2, hms: "17:20:33", wc: 0, sub: "diff", args: ["diff", "--git", "-x", "-w", FEE_DIR, NI], dur: 270, res: "ok", out: [`Index: ${F_FEE}`, "===================================================================", "…"], outN: 48 },
];
const RUN: C = { id: 14, day: 0, hms: "15:44:02", wc: 0, sub: "update", args: ["update", "--accept", "postpone", NI], dur: null, res: "running", out: ["Updating '.':", "U    src/main/resources/application-prod.yml", "U    docs/settlement/对账差异处理流程.md"] };
const notes = new Map<number, string>();
let cleared = false;
let running = false;
const startOf = (c: C) => {
  const d = new Date();
  d.setDate(d.getDate() - c.day);
  const [h, m, s] = c.hms.split(":").map(Number);
  d.setHours(h, m, s, 0);
  return d.getTime();
};
const all = () => (cleared ? [] : [...(running ? [RUN] : []), ...CMDS]);
const noteOf = (c: C) => notes.get(c.id) ?? c.note ?? "";
const item = (c: C): CmdLogItem => ({ id: c.id, started_ms: startOf(c) - (c.res === "running" ? 0 : 0), duration_ms: c.dur, wc: wcPath(c.wc), cwd: wcPath(c.wc), subcommand: c.sub, command: `svn ${c.args.join(" ")}`, result: c.res, has_note: !!noteOf(c), binary_size: c.bin ?? null });
const entry = (c: C): CmdLogEntry => ({ ...item(c), args: c.args, stdout: (c.out ?? []).concat(c.outN && c.outN > (c.out?.length ?? 0) ? [] : []).join("\n"), stderr: (c.err ?? []).join("\n"), truncated: false, note: noteOf(c) });
function matches(c: C, f: CmdLogFilter): boolean {
  if (f.wc && wcPath(c.wc) !== f.wc) return false;
  const r = f.result ?? "all";
  if (r === "failed" && c.res !== "failed" && c.res !== "cancelled") return false;
  if (r === "slow" && (c.dur ?? 0) < 10_000) return false;
  if (r !== "all" && r !== "failed" && r !== "slow" && c.res !== r) return false;
  const q = f.query?.trim().toLowerCase();
  if (!q) return true;
  return [`svn ${c.args.join(" ")}`, ...(c.out ?? []), ...(c.err ?? []), noteOf(c)].join("\n").toLowerCase().includes(q);
}
function exportText(list: C[], format: "text" | "json"): string {
  if (format === "json") return JSON.stringify(list.map(entry), null, 2);
  return list.map((c) => `# ${new Date(startOf(c)).toLocaleString()}  ${c.res}  ${c.dur ?? "-"} ms\nsvn ${c.args.join(" ")}\n${(c.out ?? []).join("\n")}${c.err ? "\n" + c.err.join("\n") : ""}${noteOf(c) ? `\n# 备注：${noteOf(c)}` : ""}\n`).join("\n");
}

// ---------- terminal, quick look, preview ----------
const TERMS_MAC: TerminalList = { terminals: [{ id: "terminal", name: "终端", available: true }, { id: "iterm", name: "iTerm", available: true }], default: "terminal" };
const TERMS_WIN: TerminalList = { terminals: [{ id: "windows_terminal", name: "Windows Terminal", available: true }, { id: "powershell", name: "PowerShell", available: true }, { id: "cmd", name: "命令提示符", available: true }], default: "windows_terminal" };
const PDF_B64 = btoa("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>endobj\n4 0 obj<</Length 60>>stream\nBT /F1 18 Tf 30 340 Td (Channel fee rates) Tj ET\nendstream endobj\n5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF");
const JAVA = `package com.yunhe.settlement.fee;

import java.math.BigDecimal;
import java.math.RoundingMode;

/** 手续费计算：按渠道取费率，结果保留两位小数。 */
public class SettlementFeeCalculator {
    private final FeeRateTable rates;

    public SettlementFeeCalculator(FeeRateTable rates) {
        this.rates = rates;
    }

    public BigDecimal calculateFee(String channel, BigDecimal amount) {
        BigDecimal rate = rates.tierFor(channel, amount);
        BigDecimal fee = amount.multiply(rate);
        return fee.setScale(2, RoundingMode.HALF_UP);
    }
}
`;
export function previewFile(path: string): FilePreview {
  const name = path.split(/[/\\]/).pop() ?? path;
  const ext = name.split(".").pop()?.toLowerCase();
  if (ext === "java") return { kind: "text", path, name, size: JAVA.length, mime: "text/x-java", text: JAVA, truncated: false };
  if (ext === "png" || ext === "svg") {
    const p = PICS[name]?.neu ?? PICS["settle-logo.png"].neu!;
    return { kind: "image", path: `data:image/svg+xml;base64,${b64(p.svg)}`, name, size: p.size, mime: "image/svg+xml", text: null, truncated: false };
  }
  if (ext === "pdf") return { kind: "pdf", path: `data:application/pdf;base64,${PDF_B64}`, name, size: 428 * 1024, mime: "application/pdf", text: null, truncated: false };
  return { kind: "other", path, name, size: 8_600_000, mime: null, text: null, truncated: false };
}

// ---------- the dispatcher ----------
let terminalApp: TerminalId | null = null;
let retention: 7 | 30 | 90 = 30;
export const exSettings = () => ({ terminal_app: terminalApp, cmdlog_retention_days: retention });
export const exPlatform = (name: string) => (/^ex-qlw-|-win$/.test(base(name)) ? "windows" : null);
export function exSetSettings(patch: Record<string, any>) {
  if ("terminal_app" in patch) terminalApp = patch.terminal_app;
  if (patch.cmdlog_retention_days) retention = patch.cmdlog_retention_days;
}
export function exReset(name: string) {
  const n = base(name);
  terminalApp = n === "ex-term-miss" ? "iterm" : null;
  running = n === "ex-log-run";
  cleared = n === "ex-log-empty";
  notes.clear();
}
export interface ExEnv {
  scenario: string;
  err: (kind: CommandError["kind"], message: string, extra?: Partial<CommandError>) => CommandError;
}
export function exMock(cmd: string, a: Record<string, any>, env: ExEnv): unknown | undefined {
  const sc = base(env.scenario);
  switch (cmd) {
    case "image_versions":
      return imageVersions(a);
    case "timeline":
      return { lanes: (a.targets as (string | Record<string, any>)[]).map((t) => timelineLane(t)) };
    case "cmdlog_list": {
      const list = all().filter((c) => matches(c, a.filter ?? {}));
      return { items: list.slice(a.offset ?? 0, (a.offset ?? 0) + (a.limit ?? 100)).map(item), total: list.length };
    }
    case "cmdlog_get": {
      const c = all().find((x) => x.id === a.id);
      if (!c) throw env.err("other", "没有这条记录");
      return entry(c);
    }
    case "cmdlog_note":
      if (String(a.text ?? "").trim()) notes.set(a.id, String(a.text));
      else notes.delete(a.id);
      return null;
    case "cmdlog_export":
      return exportText(all().filter((c) => matches(c, a.filter ?? {})), a.format === "json" ? "json" : "text");
    case "cmdlog_clear": {
      const n = all().length;
      cleared = true;
      return n;
    }
    case "cmdlog_stats":
      return { count: cleared ? 0 : 412, size_bytes: cleared ? 0 : 2_200_000 };
    case "terminal_list":
      return exPlatform(env.scenario) === "windows" ? TERMS_WIN : TERMS_MAC;
    case "open_terminal":
      if (sc === "ex-term-miss") throw env.err("tool_not_found", "没有找到 iTerm", { candidates: ["terminal"], tool: "iTerm" });
      return { app: terminalApp ?? "terminal", name: terminalApp === "iterm" ? "iTerm" : "终端", dir: a.dir };
    case "quick_look":
      return { count: (a.paths ?? []).length };
    case "preview_file":
      return previewFile(String(a.path));
    case "client_cert_list":
    case "client_cert_reminders":
      return [];
    case "bugtraq_rules":
      return { source: "none", rule: null, repo: null, manual: null, error: null };
    case "svn_status":
      if (sc === "ex-log-err") throw env.err("empty_output", "svn 命令没有任何输出");
      return undefined;
    case "quick_look_export":
      if (sc === "ex-ql-mac-repo") return new Promise(() => undefined);
      return { path: `/tmp/opensvn-ql/${String(a.url).split("/").pop()}`, name: String(a.url).split("/").pop(), size: 41_000 };
    case "svn_compare":
      if (sc !== "ex-img-cmp") return undefined;
      return { rev_a: Number(a.revA), rev_b: a.revB === "WORKING" ? null : Number(a.revB), target: a.target ?? ".", files: [{ path: "settle-logo.png", kind: "file", item: "modified", props: "none", local_change: false, conflicted: false }, { path: "settle-card.svg", kind: "file", item: "modified", props: "none", local_change: false, conflicted: false }, { path: "report-header.png", kind: "file", item: "added", props: "none", local_change: false, conflicted: false }] };
    case "svn_revision_files":
      if (sc === "ex-img-hist" && a.revision === 4796) return [{ path: F_LOGO, action: "M", kind: "file" }, { path: F_SVG, action: "M", kind: "file" }, { path: F_HEADER, action: "A", kind: "file" }];
      return undefined;
    default:
      return undefined;
  }
}
export const exWc = (i: number) => fx.workspaces[i].path;
