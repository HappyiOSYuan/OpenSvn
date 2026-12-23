import type { HookDirRule } from "../../../api/types";
import { t } from "../../../i18n";

let made = 0;
/** A directory rule of the draft; nothing is on the server before Apply. */
export const newRule = (fill: Partial<HookDirRule> = {}): HookDirRule => ({
  id: `r${Date.now().toString(36)}-${++made}`,
  enabled: true,
  name: "",
  path: "/trunk",
  recursive: true,
  allowed: [],
  exceptions: [],
  periods: [],
  message: t("这个时间段只有指定的人可以提交到这个目录。"),
  ...fill,
});
