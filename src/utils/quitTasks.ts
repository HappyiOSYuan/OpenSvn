// The question asked before a quit that would cancel an export, an import or a test run of the server
// backup. Used by the page's dialog and, with no window open, by the main process's own. Only
// erasable TypeScript.

export interface QuitTask {
  op: "dump" | "load" | "testrun";
  repo?: string;
}

export const QUIT_TITLE = "退出会取消正在进行的任务";
export const QUIT_WAIT = "继续等待";
export const QUIT_CANCEL = "取消任务并退出";

export function quitText(tasks: QuitTask[]): string {
  const names = tasks.map((t) => (t.op === "testrun" ? "服务器备份试跑" : `${t.op === "dump" ? "导出" : "导入"} ${t.repo}`));
  const after = [
    tasks.some((t) => t.op === "load") ? "未完成的仓库会清理掉" : "",
    tasks.some((t) => t.op === "dump") ? "没写完的导出文件会删除" : "",
  ].filter(Boolean);
  return `退出会取消${names.join("、")}。${after.length ? `${after.join("，")}。` : ""}`;
}
