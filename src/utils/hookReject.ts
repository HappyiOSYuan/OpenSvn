import type { HookFault } from "../api/types";
import { t } from "../i18n";

/**
 * 钩子拒绝时的文字。名字一律用 svn 报告的那个钩子；没报告就只说「服务器的钩子」，不猜。
 */
export const refusedText = (name: string | null) =>
  name ? t("服务器上的 {hook} 钩子不允许这次提交。下面是钩子的输出，原样显示。", { hook: name }) : t("服务器的钩子不允许这次提交。下面是钩子的输出，原样显示。");
export const wayText = (name: string | null) => (name ? t("提交检查（{hook} 钩子）", { hook: name }) : t("提交检查（服务器的钩子）"));
export const reasonText = (name: string | null) => (name ? t("服务器的 {hook} 钩子拒绝了提交", { hook: name }) : t("服务器的钩子拒绝了提交"));
export const notAllowedText = (name: string | null, where: string) =>
  name ? t("提交检查（{hook} 钩子）不允许现在提交到 {where}。", { hook: name, where }) : t("服务器的钩子不允许现在提交到 {where}。", { where });

/** The hook script broke on its own: nothing the person committing can change. */
export function faultText(f: HookFault): string {
  const hook = f.script;
  if (f.missing && f.program) return t("这不是你的提交有问题：服务器上的 {hook} 脚本要用的程序 {program} 不存在，每次提交都会被拒绝。请管理员停用或修好这个钩子。", { hook, program: f.program });
  if (f.missing) return t("这不是你的提交有问题：服务器上的 {hook} 脚本要用的程序不存在，每次提交都会被拒绝。请管理员停用或修好这个钩子。", { hook });
  return t("这不是你的提交有问题：服务器上的 {hook} 脚本自己运行不了，每次提交都会被拒绝。请管理员停用或修好这个钩子。", { hook });
}
