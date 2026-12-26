// "用默认程序打开", for every list of the app. A working copy file is opened as it is; a file of a revision or of the
// repository is exported to a temporary copy first (the main process makes it read-only, see electron/openTemp.ts).
import { defineStore } from "pinia";
import { appPath, openPath } from "../api/bridge";
import { runWithAuth } from "../api/runWithAuth";
import { svnExport, toCommandError } from "../api/svn";
import type { Credentials } from "../api/types";
import { copyDest } from "../utils/openCopy";
import { usePodStore } from "./pod";
import { listText } from "../i18n";
import { t } from "../i18n";

export type OpenTarget =
  | { name: string; local: string }
  | {
      name: string;
      url: string;
      /** The revision the copy is taken at (and named after); null = the newest, not known. */
      rev: number | null;
      /** How to send the export with the caller's login (the repository browser's picked account). */
      net?: <T>(fn: (c?: Credentials) => Promise<T>) => Promise<T>;
    };

export const MAX_OPEN = 10;

export const useOpenFileStore = defineStore("openFile", () => {
  const pod = usePodStore();
  let seq = 0;

  const firstLine = (e: unknown) => toCommandError(e).message.split("\n")[0];

  /** Exports the copy; null when the user cancelled. */
  async function fetchCopy(item: Extract<OpenTarget, { url: string }>): Promise<string | null> {
    const base = await appPath("open");
    if (!base) throw new Error(t("找不到临时文件夹"));
    const n = ++seq;
    const dest = copyDest(base, `${Date.now().toString(36)}-${n}-${Math.random().toString(36).slice(2, 6)}`, item.name, item.rev);
    const id = pod.task({ id: `open-copy-${n}`, wcPath: null, title: () => t("正在下载 {name}", { name: item.name }), sub: `svn export${item.rev != null ? ` -r ${item.rev}` : ""}` });
    try {
      await (item.net ?? runWithAuth)((c) => svnExport(item.url, dest, { rev: item.rev, credentials: c }));
      return dest;
    } catch (e) {
      if (toCommandError(e).kind === "cancelled") return null;
      throw e;
    } finally {
      pod.clear(id);
    }
  }

  async function run(list: OpenTarget[]) {
    const failed: { name: string; why: string }[] = [];
    const revs: (number | null)[] = [];
    for (const item of list) {
      try {
        const path = "local" in item ? item.local : await fetchCopy(item);
        if (path === null) continue;
        const msg = await openPath(path);
        if (msg === null) continue;
        if (msg) failed.push({ name: item.name, why: msg });
        else if (!("local" in item)) revs.push(item.rev);
      } catch (e) {
        failed.push({ name: item.name, why: firstLine(e) });
      }
    }
    if (failed.length) {
      const names = failed.map((f) => f.name);
      const first = failed[0];
      const title = failed.length > 1 ? () => t("{n} 个文件没能打开", { n: names.length }) : () => t("没能打开 {name}", { name: first.name });
      const sub = failed.length > 1 ? () => t("{names}：{why}", { names: listText(names), why: first.why }) : first.why;
      pod.result({ id: "open-failed", wcPath: null, tone: "err", persistent: true, title, sub });
    } else if (revs.length) {
      const same = revs.every((r) => r === revs[0]) && revs[0] != null;
      const rev0 = revs[0] ?? "";
      const what = () => (same ? t("r{rev} 的临时副本", { rev: rev0 }) : t("临时副本"));
      pod.result({ id: "open-copy-done", wcPath: null, tone: "info", persistent: false, title: () => t("打开的是 {what}，修改它不会影响仓库", { what: what() }), ttl: 6000 });
    }
  }

  /** At most MAX_OPEN at a time; more than that asks first. */
  async function open(list: OpenTarget[]) {
    pod.clear("open-many");
    if (list.length <= MAX_OPEN) return run(list);
    pod.result({
      id: "open-many",
      wcPath: null,
      tone: "warn",
      persistent: true,
      title: () => t("选了 {n} 个文件，一次最多打开 {MAX_OPEN} 个", { n: list.length, MAX_OPEN }),
      buttons: [
        {
          label: () => t("打开前 {MAX_OPEN} 个", { MAX_OPEN }),
          kind: "primary",
          run: () => {
            pod.clear("open-many");
            void run(list.slice(0, MAX_OPEN));
          },
        },
      ],
    });
  }

  return { open };
});
