// The question asked before a quit that would cancel an export, an import or a test run of the server
// backup. Used by the page's dialog and, with no window open, by the main process's own. Only
// erasable TypeScript. Functions, not constants: the language can change.
import { listText, clauses } from "../i18n/format.ts";
import { t } from "../i18n/core.ts";

export interface QuitTask {
  op: "dump" | "load" | "testrun";
  repo?: string;
}

export const quitTitle = () => t("退出会取消正在进行的任务");
export const quitWait = () => t("继续等待");
export const quitCancel = () => t("取消任务并退出");

export function quitText(tasks: QuitTask[]): string {
  const names = tasks.map((x) => (x.op === "testrun" ? t("服务器备份试跑") : x.op === "dump" ? t("导出 {repo}", { repo: x.repo ?? "" }) : t("导入 {repo}", { repo: x.repo ?? "" })));
  const after = [
    tasks.some((x) => x.op === "load") ? t("未完成的仓库会清理掉") : "",
    tasks.some((x) => x.op === "dump") ? t("没写完的导出文件会删除") : "",
  ].filter(Boolean);
  const first = t("退出会取消{tasks}。", { tasks: listText(names) });
  return after.length ? `${first}${t("{after}。", { after: clauses(after) })}` : first;
}
