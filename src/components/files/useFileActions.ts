// What the buttons and menus of the "all files" view do. One place, so the table, the inspector and the changes list agree.
import { t, type LiveText } from "../../i18n";
import { useRouter } from "vue-router";
import { revealInFolder } from "../../api/bridge";
import type { DirItem, IgnoreMode, RenameCandidate } from "../../api/types";
import { useFilesStore } from "../../stores/files";
import { usePodStore } from "../../stores/pod";
import { useWsViewStore } from "../../stores/wsView";
import { copyText } from "../../utils/clipboard";

export function useFileActions(wcPath: () => string) {
  const router = useRouter();
  const files = useFilesStore();
  const pod = usePodStore();
  const view = useWsViewStore();

  /** Absolute path of a relative one, with the working copy's own separator. */
  function abs(rel: string): string {
    const root = wcPath().replace(/[/\\]+$/, "");
    const sep = root.includes("\\") && !root.includes("/") ? "\\" : "/";
    const tail = rel === "." || rel === "" ? "" : sep + rel.split(/[/\\]/).join(sep);
    return root + tail;
  }

  const actions = {
    abs,
    reveal: (rel: string) => void revealInFolder(abs(rel)),
    async copyPath(paths: string[]) {
      await copyText(paths.map(abs).join("\n"));
      pod.result({ wcPath: wcPath(), title: paths.length > 1 ? () => t("已复制 {n} 个路径", { n: paths.length }) : () => t("已复制路径"), ttl: 2200 });
    },
    async copyText(text: string, what: LiveText) {
      await copyText(text);
      pod.result({ wcPath: wcPath(), title: what, ttl: 2200 });
    },
    revert: (paths: string[]) => {
      if (paths.length) view.confirm = { kind: "revert", files: [...paths], busy: false };
    },
    add: (paths: string[]) => {
      if (paths.length) view.confirm = { kind: "add", files: [...paths], busy: false };
    },
    del: (paths: string[]) => files.openDialog({ kind: "delete", targets: [...paths] }),
    move: (paths: string[]) => files.openDialog({ kind: "move", sources: [...paths] }),
    exclude: (path: string) => files.openDialog({ kind: "exclude", path }),
    fetch: (path: string) => files.openDialog({ kind: "fetch", path }),
    copy: (path: string) => files.openDialog({ kind: "wccopy", path }),
    rename: (path: string) => files.startRename(wcPath(), path),
    history: (path: string, blame = false) => void router.push({ name: "history", query: blame ? { path, blame: "1" } : { path } }),
    resolve: (path: string) => {
      view.focus = path;
      view.selected = [path];
      void router.push({ name: "conflict", query: { file: path } });
    },
    lock: (paths: string[]) => files.openDialog({ kind: "lock", targets: [...paths] }),
    async unlock(paths: string[]) {
      await files.doUnlock(wcPath(), paths, false);
    },
    breakLock: (item: DirItem) => {
      const entry = files.of(wcPath()).locks[item.path];
      if (entry?.info) files.openDialog({ kind: "break", path: item.path, info: entry.info });
    },
    ignore: (paths: string[], mode: IgnoreMode) => files.openDialog({ kind: "ignore", targets: [...paths], mode }),
    unignore: (path: string) => files.openDialog({ kind: "unignore", path }),
    fixPair: (c: RenameCandidate) => void files.fixRename(wcPath(), c.missing, c.untracked),
    notPair: (c: RenameCandidate) => files.dismissPair(wcPath(), c),
    manualPair: (missing: string) => files.openDialog({ kind: "pair", missing }),
    /** Show the item in the changes list. */
    inChanges(path: string) {
      view.search = "";
      view.filter = "all";
      view.selected = [path];
      view.focus = path;
      view.anchor = path;
      files.setTab(wcPath(), "changes");
    },
    showInAll: (path: string) => void files.showInAll(wcPath(), path),
  };
  return actions;
}
export type FileActions = ReturnType<typeof useFileActions>;
