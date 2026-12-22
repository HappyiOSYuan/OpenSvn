// "用默认程序打开", for every list of the app. A working copy file is opened as it is; a file of a revision or of the
// repository is exported to a temporary copy first (the main process makes it read-only, see electron/openTemp.ts).
import { defineStore } from "pinia";
import { appPath, openPath } from "../api/bridge";
import { runWithAuth } from "../api/runWithAuth";
import { svnExport, toCommandError } from "../api/svn";
import type { Credentials } from "../api/types";
import { copyDest } from "../utils/openCopy";
import { usePodStore } from "./pod";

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
  /** openPath's own reasons are Chinese; anything else is the system saying it has nothing to open the file with. */
  const reasonOf = (msg: string) => (/[\u4e00-\u9fff]/.test(msg) ? msg : `系统里可能没有能打开它的程序（${msg}）`);

  /** Exports the copy; null when the user cancelled. */
  async function fetchCopy(t: Extract<OpenTarget, { url: string }>): Promise<string | null> {
    const base = await appPath("open");
    if (!base) throw new Error("找不到临时文件夹");
    const n = ++seq;
    const dest = copyDest(base, `${Date.now().toString(36)}-${n}-${Math.random().toString(36).slice(2, 6)}`, t.name, t.rev);
    const id = pod.task({ id: `open-copy-${n}`, wcPath: null, title: `正在下载 ${t.name}`, sub: `svn export${t.rev != null ? ` -r ${t.rev}` : ""}` });
    try {
      await (t.net ?? runWithAuth)((c) => svnExport(t.url, dest, { rev: t.rev, credentials: c }));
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
    for (const t of list) {
      try {
        const path = "local" in t ? t.local : await fetchCopy(t);
        if (path === null) continue;
        const msg = await openPath(path);
        if (msg === null) continue;
        if (msg) failed.push({ name: t.name, why: reasonOf(msg) });
        else if (!("local" in t)) revs.push(t.rev);
      } catch (e) {
        failed.push({ name: t.name, why: firstLine(e) });
      }
    }
    if (failed.length) {
      const title = failed.length > 1 ? `${failed.length} 个文件没能打开` : `没能打开 ${failed[0].name}`;
      const sub = failed.length > 1 ? `${failed.map((f) => f.name).join("、")}：${failed[0].why}` : failed[0].why;
      pod.result({ id: "open-failed", wcPath: null, tone: "err", persistent: true, title, sub });
    } else if (revs.length) {
      const what = revs.every((r) => r === revs[0]) && revs[0] != null ? `r${revs[0]} 的临时副本` : "临时副本";
      pod.result({ id: "open-copy-done", wcPath: null, tone: "info", persistent: false, title: `打开的是 ${what}，修改它不会影响仓库`, ttl: 6000 });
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
      title: `选了 ${list.length} 个文件，一次最多打开 ${MAX_OPEN} 个`,
      buttons: [
        {
          label: `打开前 ${MAX_OPEN} 个`,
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
