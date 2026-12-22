import type { PreflightChoice, PreflightFile } from "../api/types";
import { platformName } from "../platform";
import { trashName } from "./conflict";
import { splitPath } from "./wc";
import { t } from "../i18n/core.ts";

/** 更新前冲突预告用到的文案。后端的「改动挨着」按保守判断算重叠，所以这里一律说「可能 / 预计」。 */
export const CHOICE_LABEL: Record<PreflightChoice, string> = {
  get later() {
    return t("更新后再看");
  },
  get local() {
    return t("以本地为准");
  },
  get server() {
    return t("以服务器为准");
  },
};

/** 路径显示：Windows 上用反斜杠。 */
export const showPath = (p: string) => (platformName.value === "windows" ? p.replace(/\//g, "\\") : p);

export function nameDir(path: string): { name: string; dir: string } {
  const { name, dir } = splitPath(path);
  return { name, dir: showPath(dir.replace(/\/$/, "")) };
}

export type OvTone = "warn" | "calm" | "info";
/** 类别标签：[文字, 补充, 颜色]。 */
export function categoryOf(f: PreflightFile): { label: string; note: string; tone: OvTone } {
  switch (f.hint) {
    case "binary":
      return { label: t("二进制"), note: t("不能合并"), tone: "warn" };
    case "property":
      return { label: t("属性两边都改了"), note: "", tone: "warn" };
    case "local_edit_server_delete":
      return { label: t("服务器删了或搬走了"), note: t("你改过它"), tone: "warn" };
    case "local_delete_server_edit":
      return { label: t("你本地删了"), note: t("更新会把它放回来"), tone: "info" };
    case "both_added":
      return { label: t("两边都新增了同名文件"), note: "", tone: "warn" };
    default:
      return f.overlap ? { label: t("改动重叠或挨着"), note: t("svn 多半合并不了"), tone: "warn" } : { label: t("改在不同处"), note: t("多半能自动合并"), tone: "calm" };
  }
}

/** 你这一边改了什么（第二行）。 */
export function mineFact(f: PreflightFile): { kind: "num"; a: number; d: number } | { kind: "text"; text: string } {
  if (f.local_status === "deleted") return { kind: "text", text: t("已删除") };
  if (f.local_status === "property" && f.local_added == null) return { kind: "text", text: t("属性改过") };
  if (f.local_status === "same_name_added") return { kind: "text", text: f.local_added != null ? t("新文件 {local_added} 行", { local_added: f.local_added }) : t("新文件") };
  if (f.local_added == null || f.local_removed == null) return { kind: "text", text: f.binary ? t("二进制文件改过") : t("改过") };
  return { kind: "num", a: f.local_added, d: f.local_removed };
}

/** 服务器那一边：最新一次提交，和一共几次。 */
export function serverFact(f: PreflightFile, narrow: boolean): { rev: string; who: string; more: string } {
  const c = f.incoming[0];
  if (!c) return { rev: "", who: t("服务器改过"), more: "" };
  const more = f.incoming_total > 1 ? t("等 {incoming_total} 次提交", { incoming_total: f.incoming_total }) : "";
  return { rev: `r${c.revision}`, who: narrow ? "" : c.author, more };
}

/** 选了以后会怎样（一句话，写清代价）。选「更新后再看」没有。 */
export function consequence(f: PreflightFile, c: PreflightChoice): string | null {
  const v = f.incoming[0] ? `r${f.incoming[0].revision}` : t("服务器");
  const trash = trashName();
  const mine = f.local_added != null && f.local_removed != null && (f.local_added || f.local_removed) ? `+${f.local_added} −${f.local_removed}` : "";
  if (c === "local") {
    switch (f.hint) {
      case "binary":
        return t("保留你的文件。{version} 的版本不会用上，提交时会换回你的版本。", { version: v });
      case "property":
        return t("属性用你的值。服务器改的属性不会保留，提交时会把它撤掉。");
      case "local_edit_server_delete":
        return t("保留你的文件。服务器上的删除不会进到你的文件里，提交时它会重新出现在服务器上。");
      case "local_delete_server_edit":
        return t("保持删除：变成一条「删除」改动，提交时服务器上的这个文件也会被删掉。");
      case "both_added":
        return t("保留你新增的文件。{version} 新增的同名文件不会用上，提交时会换成你的版本。", { version: v });
      default:
        return t("保留你的整个文件。{version} 对它的改动不会进到你的文件里，提交时会把这些改动撤掉。", { version: v });
    }
  }
  if (c === "server") {
    switch (f.hint) {
      case "property":
        return t("放弃你对属性的改动，用服务器的值。");
      case "local_edit_server_delete":
        return t("你的版本先移到{trash}，再跟着服务器删除或搬走。", { trash });
      case "local_delete_server_edit":
        return t("放回来，内容是 {version} 的版本，和照常更新一样。", { version: v });
      case "both_added":
        return t("你新增的文件先移到{trash}，再换成 {version} 新增的那个。", { trash, version: v });
      default:
        return mine ? t("你的版本先移到{trash}，再换成 {version} 的内容。你的 {mine}改动不会留在文件里。", { trash, version: v, mine }) : t("你的版本先移到{trash}，再换成 {version} 的内容。你的改动不会留在文件里。", { trash, version: v });
    }
  }
  return null;
}

/** 结果说明里文件的标签。 */
export function conflictLabel(f: PreflightFile): string {
  if (f.tree) return t("树冲突");
  if (f.hint === "binary") return t("二进制冲突");
  if (f.hint === "property") return t("属性冲突");
  return t("文本冲突");
}

/**
 * 撤销更新时挡住它的冲突：工作副本里的冲突，去掉这次更新自己留下的（它们的本地内容在快照里，撤销会一起处理）。
 * `snapPaths` 是快照里的文件，`own` 是更新留下的冲突。
 */
export function olderConflicts(conflicted: string[], snapPaths: string[], own: string[] = []): string[] {
  const n = (x: string) => x.replace(/\\/g, "/");
  const mine = new Set([...snapPaths, ...own].map(n));
  return conflicted.filter((c) => !mine.has(n(c)));
}
