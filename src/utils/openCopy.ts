import { t } from "../i18n/core.ts";
// Paths of "open with the default application". Pure, so the unit tests can run it.

/** Characters a file name may not have (Windows is the strictest). */
const BAD = /[<>:"/\\|?*\u0000-\u001f]/g;

/** The name of a temporary copy: the revision goes in front of the extension ("报价-r12.xlsx"), so the association still works. */
export function copyName(name: string, rev: number | null): string {
  const clean = name.replace(BAD, "_").replace(/[. ]+$/, "") || t("文件");
  if (rev == null) return clean;
  const dot = clean.lastIndexOf(".");
  return dot > 0 ? `${clean.slice(0, dot)}-r${rev}${clean.slice(dot)}` : `${clean}-r${rev}`;
}

/** `base/unique/name-rN.ext`: one folder per copy, so equal names (other folders, other repositories) never collide. */
export function copyDest(base: string, unique: string, name: string, rev: number | null): string {
  const sep = base.includes("\\") ? "\\" : "/";
  return [base.replace(/[/\\]+$/, ""), unique, copyName(name, rev)].join(sep);
}

/** Absolute path of a working copy item, with the working copy's own separator. */
export function absIn(wcPath: string, rel: string): string {
  const root = wcPath.replace(/[/\\]+$/, "");
  const sep = root.includes("\\") && !root.includes("/") ? "\\" : "/";
  return rel === "." || rel === "" ? root : root + sep + rel.split(/[/\\]/).join(sep);
}
