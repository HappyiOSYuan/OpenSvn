// Demo data for branches, tags, switch and merge (npm run dev:mock). Names, authors and revisions
// follow DesignMockups/branches/data.js; nothing here reaches a real server.
import type { BranchItem, MergePreview, RepoBranches, RepoLayout, RepoListEntry, SvnLogEntry } from "../api/types";

const ROOT = "svn://repo.internal/commerce/settlement";

const item = (kind: BranchItem["kind"], name: string, rev: number, author: string, date: string): BranchItem => ({
  kind,
  name,
  url: kind === "trunk" ? `${ROOT}/trunk` : `${ROOT}/${kind === "branch" ? "branches" : "tags"}/${name}`,
  rev,
  author,
  date,
});

export const branchItems: BranchItem[] = [
  item("trunk", "trunk", 4826, "林致远", "2026-12-18T09:12:44.000000Z"),
  item("branch", "release-3.9", 3918, "高远", "2026-12-17T16:03:10.000000Z"),
  item("branch", "coupon-stacking", 3308, "高远", "2026-12-16T11:20:31.000000Z"),
  item("branch", "release-1.12", 2960, "许嘉宁", "2026-11-02T10:08:02.000000Z"),
  item("tag", "v3.8.2", 3801, "许嘉宁", "2026-11-28T14:40:00.000000Z"),
  item("tag", "v3.8.1", 3702, "许嘉宁", "2026-11-14T10:15:00.000000Z"),
  item("tag", "v3.8.0", 3610, "高远", "2026-10-30T17:45:00.000000Z"),
  item("tag", "v3.7.4", 3511, "高远", "2026-10-12T09:30:00.000000Z"),
];

export function layoutFor(currentUrl: string): RepoLayout {
  const hit = branchItems.find((b) => currentUrl.startsWith(b.url));
  return {
    repo_root: ROOT,
    project_root: ROOT,
    current: hit
      ? { kind: hit.kind, name: hit.name, url: currentUrl }
      : { kind: "trunk", name: "trunk", url: `${ROOT}/trunk` },
    branches_url: `${ROOT}/branches`,
    tags_url: `${ROOT}/tags`,
  };
}

/** The repository's HEAD: ahead of the last change of any single branch. */
export const HEAD_REV = 4831;

export function branchList(noDir = false): RepoBranches {
  if (noDir) return { project_root: ROOT, has_trunk: true, has_branches_dir: false, has_tags_dir: false, head: HEAD_REV, items: branchItems.filter((b) => b.kind === "trunk") };
  return { project_root: ROOT, has_trunk: true, has_branches_dir: true, has_tags_dir: true, head: HEAD_REV, items: branchItems };
}

export const ROOT_URL = ROOT;
/** Working-copy "branch" field for a URL: trunk, branches/x or tags/x. */
export function branchField(url: string): string {
  const m = /(trunk|branches\/[^/]+|tags\/[^/]+)(?:\/|$)/.exec(url);
  return m ? m[1] : "trunk";
}

const entry = (name: string, kind: "dir" | "file", parent: string, rev: number, size: number | null = null): RepoListEntry => ({
  name,
  kind,
  url: `${parent}/${name}`,
  size,
  rev,
  author: "林致远",
  date: "2026-12-18T09:12:44.000000Z",
});

export function listOf(url: string): RepoListEntry[] {
  const u = url.replace(/\/$/, "");
  if (u === ROOT) return [entry("branches", "dir", u, 3918), entry("tags", "dir", u, 3801), entry("trunk", "dir", u, 4826)];
  if (u === `${ROOT}/branches`) return branchItems.filter((b) => b.kind === "branch").map((b) => entry(b.name, "dir", u, b.rev));
  if (u === `${ROOT}/tags`) return branchItems.filter((b) => b.kind === "tag").map((b) => entry(b.name, "dir", u, b.rev));
  return [entry("src", "dir", u, 4820), entry("docs", "dir", u, 4811), entry("pom.xml", "file", u, 4790, 4096), entry("README.md", "file", u, 4502, 1280)];
}

const rev = (revision: number, author: string, date: string, message: string): SvnLogEntry => ({
  revision,
  author,
  date,
  message,
  changed_paths: [],
});

/** The five revisions of coupon-stacking that are not in trunk yet. */
export const eligibleRevs: SvnLogEntry[] = [
  rev(3291, "高远", "2026-12-15T10:02:00.000000Z", "优惠券叠加规则：新增规则模型"),
  rev(3296, "高远", "2026-12-15T15:40:00.000000Z", "叠加规则校验与冲突提示"),
  rev(3299, "宋可欣", "2026-12-16T09:18:00.000000Z", "运营后台：叠加规则配置页"),
  rev(3305, "高远", "2026-12-16T14:05:00.000000Z", "模板列表支持叠加标记"),
  rev(3308, "宋可欣", "2026-12-16T11:20:31.000000Z", "叠加规则文案调整"),
];

/** Trunk revisions a branch does not have yet (a sync from trunk). */
export const syncRevs: SvnLogEntry[] = [
  rev(4812, "林致远", "2026-12-16T10:30:00.000000Z", "结算页：金额取整统一走 MoneyUtil"),
  rev(4820, "宋可欣", "2026-12-17T15:12:00.000000Z", "修复退款单状态回写重复"),
  rev(4826, "林致远", "2026-12-18T09:12:44.000000Z", "渠道费率表增加生效日期"),
];

export function previewOf(revs: number[]): MergePreview {
  const files = [
    { path: "src/main/java/com/yunhe/coupon/StackRule.java", status: "A", prop_status: "", conflict: false, prop: false, mergeinfo: false },
    { path: "src/main/java/com/yunhe/coupon/StackRuleValidator.java", status: "A", prop_status: "", conflict: false, prop: false, mergeinfo: false },
    { path: "src/main/java/com/yunhe/coupon/CouponService.java", status: "U", prop_status: "", conflict: false, prop: false, mergeinfo: false },
    { path: "src/views/TemplateList.vue", status: "C", prop_status: "", conflict: true, prop: false, mergeinfo: false },
    { path: "src/views/StackRuleForm.vue", status: "U", prop_status: "", conflict: false, prop: false, mergeinfo: false },
    { path: "src/locales/zh-CN.json", status: "U", prop_status: "", conflict: false, prop: false, mergeinfo: false },
    { path: ".", status: "", prop_status: "U", conflict: false, prop: true, mergeinfo: true },
  ];
  return { files: revs.length > 0 && revs.length < 3 ? files.slice(0, 3).concat(files.slice(-1)) : files, skipped: [] };
}
