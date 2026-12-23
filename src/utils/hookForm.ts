/** Pure helpers of the hook settings pages: restricted time, principals, secrets, names of the hooks. */
import type { HookName, HookPeriod, HookState } from "../api/types";
import { listText, t } from "../i18n";

const stdHook = (name: HookName, title: () => string) => ({
  name,
  get title() {
    return title();
  },
});
export const PRE_HOOKS = [
  stdHook("start-commit", () => t("准备提交前")),
  stdHook("pre-commit", () => t("提交写入前")),
  stdHook("pre-revprop-change", () => t("修改历史属性前")),
  stdHook("pre-lock", () => t("锁定文件前")),
  stdHook("pre-unlock", () => t("解锁文件前")),
];
export const POST_HOOKS = [
  stdHook("post-commit", () => t("提交完成后")),
  stdHook("post-revprop-change", () => t("修改历史属性后")),
  stdHook("post-lock", () => t("锁定文件后")),
  stdHook("post-unlock", () => t("解锁文件后")),
];
export const ALL_HOOKS = [...PRE_HOOKS, ...POST_HOOKS];
export const isHook = (name: string): name is HookName => ALL_HOOKS.some((h) => h.name === name);
export const hookTitle = (name: string) => ALL_HOOKS.find((h) => h.name === name)?.title ?? name;
export const isPost = (name: string) => name.startsWith("post-");

/** A tag's tone and text for what a hook is doing. `logOnly`: it records and notifies nobody. */
export function stateTag(state: HookState | "draft", hook: string, logOnly = false): { tone: string; text: string } {
  if (state === "draft") return { tone: "pri", text: t("草稿未生效") };
  if (state === "active") {
    if (!isPost(hook)) return { tone: "ok", text: t("拦截中") };
    return { tone: "info", text: logOnly ? t("记录中") : t("通知中") };
  }
  const map: Record<Exclude<HookState, "active">, [string, string]> = {
    no_rule: ["hollow", t("已开无规则")],
    error: ["err", t("脚本出错")],
    sample: ["err", t("示例脚本")],
    manual: ["warn", t("手工脚本")],
    custom: ["neu", t("自己的脚本")],
    disabled: ["neu", t("已停用")],
    none: ["neu", t("未创建")],
  };
  return { tone: map[state][0], text: map[state][1] };
}

// ---------- restricted time ----------
export const DAYS = [1, 2, 3, 4, 5, 6, 7];
export const dayChar = (d: number) => [t("一"), t("二"), t("三"), t("四"), t("五"), t("六"), t("日")][d - 1];
export const dayName = (d: number) => [t("周一"), t("周二"), t("周三"), t("周四"), t("周五"), t("周六"), t("周日")][d - 1];

export function daysText(days: number[]): string {
  const s = [...new Set(days)].sort((a, b) => a - b);
  if (!s.length) return t("未选星期");
  if (s.length === 7) return t("每天");
  if (s.join() === "1,2,3,4,5") return t("周一至周五");
  return listText(s.map(dayName));
}
export const isAllDay = (p: HookPeriod) => p.start === "00:00" && p.end === "24:00";
export const isOvernight = (p: HookPeriod) => p.end !== "24:00" && minutes(p.end) < minutes(p.start);
export function periodText(p: HookPeriod): string {
  const days = daysText(p.days);
  if (isAllDay(p)) return t("{days}全天", { days });
  if (isOvernight(p)) return t("{days} {start} 至次日 {end}", { days, start: p.start, end: p.end });
  return t("{days} {start} 至 {end}", { days, start: p.start, end: p.end });
}
/** Periods of the same days are written once: "周一至周五 00:00 至 09:00、18:00 至 24:00". */
export function periodsText(periods: HookPeriod[]): string {
  if (!periods.length) return t("任何时间");
  const groups = new Map<string, HookPeriod[]>();
  for (const p of periods) {
    const key = [...new Set(p.days)].sort((a, b) => a - b).join();
    groups.set(key, [...(groups.get(key) ?? []), p]);
  }
  return [...groups.values()]
    .map((list) => {
      if (list.length === 1 || list.some(isAllDay)) return list.map(periodText).join(t("；"));
      const ranges = list.map((p) => (isOvernight(p) ? t("{start} 至次日 {end}", { start: p.start, end: p.end }) : t("{start} 至 {end}", { start: p.start, end: p.end })));
      return t("{days} {ranges}", { days: daysText(list[0].days), ranges: listText(ranges) });
    })
    .join(t("；"));
}

export function minutes(time: string): number {
  const [h, m] = time.split(":").map(Number);
  return (h || 0) * 60 + (m || 0);
}
/** "9:5" is not a time; "9:00" becomes "09:00"; anything else is returned as typed. */
export function tidyTime(v: string): string {
  // \uff1a is the full width colon.
  const m = /^\s*(\d{1,2})[:\uff1a](\d{2})\s*$/.exec(v);
  return m ? `${m[1].padStart(2, "0")}:${m[2]}` : v.trim();
}
export const validStart = (v: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(v);
export const validEnd = (v: string) => validStart(v) || v === "24:00";
export function periodProblem(p: HookPeriod): string {
  if (!p.days.length) return t("至少选一天");
  if (!validStart(p.start)) return t("开始时间要写成 00:00 到 23:59");
  if (!validEnd(p.end)) return t("结束时间要写成 00:00 到 24:00");
  if (p.start === p.end) return t("开始和结束时间不能一样");
  return "";
}

/** Restricted minutes of each day of the week (index 0 = Monday), overnight periods spilling over. */
export function weekCover(periods: HookPeriod[]): [number, number][][] {
  const days: [number, number][][] = DAYS.map(() => []);
  if (!periods.length) return DAYS.map(() => [[0, 1440]]);
  for (const p of periods) {
    if (periodProblem(p)) continue;
    const s = minutes(p.start);
    const e = minutes(p.end);
    for (const d of p.days) {
      if (e > s) days[d - 1].push([s, e]);
      else {
        days[d - 1].push([s, 1440]);
        if (e > 0) days[d % 7].push([0, e]);
      }
    }
  }
  return days.map((list) => {
    const out: [number, number][] = [];
    for (const [s, e] of list.sort((a, b) => a[0] - b[0])) {
      const last = out[out.length - 1];
      if (last && s <= last[1]) last[1] = Math.max(last[1], e);
      else out.push([s, e]);
    }
    return out;
  });
}
export const clock = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

/** Outside working hours: weekday nights and mornings, and the whole weekend. */
export const offHours = (): HookPeriod[] => [
  { days: [1, 2, 3, 4, 5], start: "00:00", end: "09:00" },
  { days: [1, 2, 3, 4, 5], start: "18:00", end: "24:00" },
  { days: [6, 7], start: "00:00", end: "24:00" },
];

/** Weekday, time and zone of the server, read from its own offset (not this computer's). */
export function serverClock(iso: string): { day: number; time: string; zone: string } {
  const m = /^(\d{4})-(\d\d)-(\d\d)T(\d\d:\d\d)(?::\d\d(?:\.\d+)?)?(Z|[+-]\d\d:?\d\d)?$/.exec(iso);
  if (!m) return { day: 1, time: "00:00", zone: "" };
  const day = new Date(Date.UTC(+m[1], +m[2] - 1, +m[3])).getUTCDay() || 7;
  const off = (m[5] ?? "").replace(":", "");
  const hours = off && off !== "Z" ? `${off[0]}${Number(off.slice(1, 3))}${off.slice(3) === "00" ? "" : `:${off.slice(3)}`}` : "";
  return { day, time: m[4], zone: hours === "+8" ? t("东八区") : `UTC${hours}` };
}

// ---------- principals ----------
export const isGroup = (p: string) => p.startsWith("@");
export interface People {
  users: { name: string; enabled: boolean }[];
  groups: { name: string; members: string[] }[];
}
/** `user` is named, directly or through a group. */
export function covers(list: string[], user: string, people: People): boolean {
  return list.some((p) => (isGroup(p) ? !!people.groups.find((g) => g.name === p.slice(1))?.members.includes(user) : p === user));
}
export const names = (list: string[]) => (list.length ? listText(list) : t("没有人"));

// ---------- the webhook address is a secret ----------
/** Where it goes stays readable; the path and the key do not. */
export function maskUrl(url: string): string {
  if (!url) return "";
  const m = /^(https?:\/\/[^/?#]+)(.*)$/i.exec(url);
  const [head, rest] = m ? [m[1], m[2]] : ["", url];
  if (!rest || rest === "/") return url;
  return `${head}/••••••••${rest.length > 8 ? rest.slice(-4) : ""}`;
}
/** An error text from the server may quote the address. */
export const hideUrl = (text: string, url: string) => (url ? text.split(url).join(maskUrl(url)) : text);

/** Whether a moment is inside the restricted periods (none set: always). */
export function inPeriods(periods: HookPeriod[], day: number, time: string): boolean {
  if (!periods.length) return true;
  const before = day === 1 ? 7 : day - 1;
  return periods.some((p) =>
    isOvernight(p) ? (p.days.includes(day) && time >= p.start) || (p.days.includes(before) && time < p.end) : p.days.includes(day) && time >= p.start && time < p.end,
  );
}
/** `path` is the folder itself or inside it; not recursive: its direct children only. */
export function under(path: string, dir: string, recursive = true): boolean {
  const base = dir === "/" ? "" : dir;
  return path === dir || (path.startsWith(`${base}/`) && (recursive || !path.slice(base.length + 1).includes("/")));
}

/** The moment svn runs the hook, in words. */
export function hookWhen(name: string): string {
  switch (name) {
    case "start-commit": return t("准备提交前（未传文件）");
    case "pre-commit": return t("提交写入前（可拦截）");
    case "post-commit": return t("提交完成后（通知与提示）");
    case "pre-revprop-change": return t("修改版本属性前（如提交说明）");
    case "post-revprop-change": return t("修改版本属性后");
    case "pre-lock": return t("锁定文件前");
    case "post-lock": return t("锁定文件后");
    case "pre-unlock": return t("解锁文件前");
    case "post-unlock": return t("解锁文件后");
    default: return "";
  }
}

/** OpenSvn settings files named in `modified`: they cannot be read, so their part is not filled in. */
export function unreadable(modified: string[]): { file: string; part: string; guard: boolean }[] {
  const PARTS: Record<string, string> = {
    "opensvn-commit-rules.conf": t("提交规则（说明、单号、大小、类型）的设置"),
    "opensvn-dir-rules.conf": t("目录规则"),
    "opensvn-post-message.conf": t("提交成功提示的设置"),
    "opensvn-post-commit.conf": t("群机器人通知的设置"),
  };
  return modified.flatMap((file): { file: string; part: string; guard: boolean }[] => {
    if (file === "opensvn-merge-guard.conf") return [{ file, part: t("合并检查的名单"), guard: true }];
    const hook = /^opensvn-(.+)\.conf$/.exec(file)?.[1];
    const part = PARTS[file] ?? (hook ? t("{title}的设置", { title: hookTitle(hook as HookName) }) : null);
    return part ? [{ file, part, guard: false }] : [];
  });
}
