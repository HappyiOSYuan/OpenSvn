import type { VerifyResult } from "../api/types";
import type { Check } from "../stores/verify";
import { relativeDateTime } from "./format";
import { t } from "../i18n/core.ts";
import { listText } from "../i18n/format.ts";

/** Which versions are broken, in a few words. The core keeps at most 100 numbers. */
export function failedText(r: VerifyResult): string {
  const f = r.failed_revisions;
  if (!f.length) return t("没有定位到版本号");
  if (f.length <= 3) return t("{revs} 出错", { revs: listText(f.map((n) => `r${n}`)) });
  const revs = listText(f.slice(0, 3).map((n) => `r${n}`));
  return f.length >= 100 ? t("{revs} 等至少 {n} 个版本出错", { revs, n: f.length }) : t("{revs} 等 {n} 个版本出错", { revs, n: f.length });
}
export const checkedAt = (r: VerifyResult) => relativeDateTime(new Date(r.time * 1000).toISOString());
/** `r1840 / r4812`; before the total is known there is no percentage. */
export const checkText = (c: Check) => (c.total ? `r${c.revision} / r${c.total}` : c.revision ? `r${c.revision}` : t("正在准备"));
export const checkPct = (c: Check) => (c.total ? Math.min(100, Math.round((c.revision / c.total) * 100)) : null);
