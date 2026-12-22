// How one account's access in a repository is put into words (the accounts page).
import type { AccessSource, RepoAccess } from "../api/types";
import { t } from "../i18n/core.ts";

export type GroupKey = RepoAccess["summary"] | "conf";
export const GROUPS: { key: GroupKey; label: string; hint: string }[] = [
  { key: "mixed", get label() { return t("按目录不同"); }, get hint() { return t("含子路径单独规则"); } },
  { key: "rw", get label() { return t("读写"); }, get hint() { return t("整个仓库可提交"); } },
  { key: "r", get label() { return t("只读"); }, get hint() { return t("仅可检出与查看"); } },
  { key: "none", get label() { return t("无权限"); }, get hint() { return t("无访问权限"); } },
  { key: "conf", get label() { return t("未使用此权限文件"); }, get hint() { return t("按仓库 svnserve.conf 实际设置"); } },
];
export const groupOf = (r: RepoAccess): GroupKey => (r.judged_by === "server_conf" ? "conf" : r.summary);
export const ACCESS: Record<string, { label: string; cls: string }> = { rw: { get label() { return t("读写"); }, cls: "rw" }, r: { get label() { return t("只读"); }, cls: "r" }, "": { get label() { return t("无权限"); }, cls: "no" } };

export const whoText = (p: string) => (p === "*" ? t("所有人 (*)") : p === "$authenticated" ? t("登录的账号") : p === "$anonymous" ? t("匿名访问") : p);
export const sectionText = (repo: string, s: AccessSource) => (s.scope === "repo" ? `[${repo}:${s.section_path}]` : `[${s.section_path}]`);
export const scopeText = (s: AccessSource) => (s.scope === "repo" ? t("仅本仓库") : t("所有仓库"));

const RANK: Record<string, number> = { rw: 2, write: 2, r: 1, read: 1 };
const rank = (a: string) => RANK[a] ?? 0;
/** The rules would give more than `svnserve.conf` lets anybody do. */
export function cappedBy(r: RepoAccess, access: string, s: AccessSource | null): string {
  const ruled = Math.max(0, ...(s?.rules ?? []).map((x) => rank(x.access)));
  if (!(r.judged_by === "authz" && ruled > rank(access))) return "";
  return access === "r" ? t("svnserve.conf 把这个仓库限制为最多只读") : t("svnserve.conf 把这个仓库限制为最多无权限");
}

/** What `auth-access` / `anon-access` let a logged-in account do, for repositories judged by them. */
export function confText(r: RepoAccess): string {
  const auth = rank(r.auth_access);
  const anon = rank(r.anon_access);
  if (anon === 2) return t("匿名可读写");
  const logged = auth === 2 ? t("登录后可读写") : auth === 1 ? t("登录后只读") : "";
  if (anon === 1) return auth === 2 ? t("匿名可读，登录后可读写") : t("匿名可读，登录后只读");
  return logged || t("不允许访问");
}
