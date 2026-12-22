import type { VerifyResult } from "../api/types";
import type { Check } from "../stores/verify";
import { relativeDateTime } from "./format";

/** Which versions are broken, in a few words. The core keeps at most 100 numbers. */
export function failedText(r: VerifyResult): string {
  const f = r.failed_revisions;
  if (!f.length) return "没有定位到版本号";
  if (f.length <= 3) return `${f.map((n) => `r${n}`).join("、")} 出错`;
  return `r${f[0]}、r${f[1]}、r${f[2]} 等${f.length >= 100 ? "至少 " : " "}${f.length} 个版本出错`;
}
export const checkedAt = (r: VerifyResult) => relativeDateTime(new Date(r.time * 1000).toISOString());
/** `r1840 / r4812`; before the total is known there is no percentage. */
export const checkText = (c: Check) => (c.total ? `r${c.revision} / r${c.total}` : c.revision ? `r${c.revision}` : "正在准备");
export const checkPct = (c: Check) => (c.total ? Math.min(100, Math.round((c.revision / c.total) * 100)) : null);
