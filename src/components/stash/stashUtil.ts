import type { StashFile } from "../../api/types";

/** 贮藏里一个文件的徽标：[类名, 字符]。 */
export function statusBadge(f: StashFile): [string, string] {
  switch (f.restore_action) {
    case "write_add":
      return ["A", "A"];
    case "write_untracked":
      return ["U", "?"];
    case "delete":
      return ["D", "D"];
    case "props":
      return ["M", "M"];
    default:
      return ["M", "M"];
  }
}
