import { copyText } from "./clipboard";
import { readText, t, type LiveText } from "../i18n/core.ts";

/** What a commit result says about the server's post-commit hook. */
export interface PostCommitInfo {
  server_message?: string;
  post_commit_warning?: string;
}

/** svn's warning without its own header line, when there is something after it. */
export function warningText(w: string): string {
  const [head, ...rest] = w.split("\n");
  return rest.join("\n").trim() || head;
}

/**
 * The changes to a "committed" pod entry: the server's message on a second line, or a failed hook
 * as a warning that says the commit is done. Without either, nothing changes.
 */
export function postCommitPod<B extends { label: LiveText; kind?: "primary" | "secondary" | "link"; run: () => void }>(res: PostCommitInfo, title: LiveText, buttons: B[] = []) {
  const oneLine = (s: string) => s.split("\n").filter(Boolean).join(" ");
  if (res.post_commit_warning) {
    const text = res.post_commit_warning;
    return {
      title: () => t("提交已经成功，但服务器的提交后钩子报错了"),
      line2: () => t("{title}。{detail}", { title: readText(title), detail: oneLine(warningText(text)) }),
      tone: "warn" as const,
      persistent: true,
      buttons: [{ label: () => t("复制原文"), kind: "secondary" as const, run: () => void copyText(text) }, ...buttons],
    };
  }
  if (res.server_message) {
    const text = res.server_message;
    return { title: () => readText(title), line2: oneLine(text), ttl: 12000, closable: true, buttons: [{ label: () => t("复制提示"), kind: "secondary" as const, run: () => void copyText(text) }, ...buttons] };
  }
  return {};
}
