// Demo data for the "all files" view (npm run dev:mock): a small tree of the main demo working copy with the cases
// the backend reports: a rename done in the file manager (missing + untracked), a needs-lock workbook locked by someone
// else, a directory with svn:externals, a lock of ours, ignored build output and a pending move. Nothing here touches disk.
import type {
  CommandError,
  DirItem,
  FileOpUndoResult,
  IgnoreChange,
  ItemDetail,
  LockInfo,
  LockOutcome,
  MoveResult,
  RenameCandidate,
} from "../api/types";

const day = (daysAgo: number, h: number, m: number) => {
  const d = new Date();
  d.setHours(h, m, 0, 0);
  d.setDate(d.getDate() - daysAgo);
  return d;
};
const iso = (d: Date) => d.toISOString().replace(/\.\d+Z$/, "Z");

const err = (kind: CommandError["kind"], message: string, extra: Partial<CommandError> = {}): CommandError => ({ kind, code: null, message, ...extra });

function item(path: string, over: Partial<DirItem> = {}): DirItem {
  const name = path.split("/").pop() ?? path;
  return {
    name,
    path,
    kind: "file",
    status: "normal",
    prop_status: "none",
    revision: 4821,
    commit_revision: 4796,
    commit_author: "linzhiyuan",
    commit_date: iso(day(3, 16, 42)),
    locked: false,
    lock: null,
    switched: false,
    external: false,
    needs_lock: false,
    has_props: false,
    props: [],
    moved_from: null,
    moved_to: null,
    copied: false,
    mtime: day(3, 16, 42).getTime(),
    size: 2048,
    readonly: false,
    child_changes: null,
    ...over,
  };
}

const dir = (path: string, over: Partial<DirItem> = {}) => item(path, { kind: "dir", size: null, child_changes: 0, ...over });

/** What the repository says about the locks (`svn_lock_info`); the workbook is locked by another person. */
const SHEET = "docs/渠道清分对账表.xlsx";
const serverLocks: Record<string, { owner: string; comment: string; created: string }> = {
  [SHEET]: { owner: "zhouwen", comment: "月末对账，改完会解锁", created: iso(day(0, 9, 12)) },
};
let mineLocked = false;

const tree: Record<string, DirItem[]> = {
  "": [
    dir("src", { child_changes: 4 }),
    dir("docs", { child_changes: 1, mtime: day(0, 9, 30).getTime() }),
    dir("libs", { has_props: true, props: ["svn:externals"], external: false, child_changes: 0 }),
    dir("archive", { status: "excluded", depth: "exclude", revision: null, commit_revision: null, commit_author: null, commit_date: null, mtime: null }),
    dir("build", { status: "ignored", revision: null, commit_revision: null, commit_author: null, commit_date: null }),
    item("pom.xml", { size: 6184 }),
    item("README.md", { status: "modified", size: 3120, mtime: day(0, 10, 4).getTime() }),
    item("settings.local.xml", { status: "unversioned", revision: null, commit_revision: null, commit_author: null, commit_date: null, size: 412 }),
  ],
  docs: [
    item(SHEET, { needs_lock: true, has_props: true, props: ["svn:needs-lock"], readonly: true, size: 184_320, commit_author: "zhouwen" }),
    // Renamed in the file manager: the old name is missing, the new one is untracked.
    item("docs/季度对账说明-2026Q4.docx", { status: "missing", size: null, mtime: null }),
    item("docs/季度对账说明-终稿.docx", { status: "unversioned", revision: null, commit_revision: null, commit_author: null, commit_date: null, size: 52_340 }),
    item("docs/接口约定.md", { status: "added", moved_from: "docs/api-notes.md", copied: true, revision: null, size: 8_902 }),
    item("docs/api-notes.md", { status: "deleted", moved_to: "docs/接口约定.md", mtime: null, size: null }),
    item("docs/清分流程.png", { size: 91_220, locked: true, lock: { owner: "linzhiyuan", comment: "改流程图", created: iso(day(0, 8, 47)) } }),
  ],
  libs: [
    dir("libs/vendor", { external: true, status: "external", child_changes: 0 }),
    item("libs/README.txt", { size: 640 }),
  ],
  src: [
    dir("src/modules", { child_changes: 4 }),
    item("src/Application.java", { size: 1_804 }),
  ],
};

const detailOf = (path: string): ItemDetail => {
  const found = Object.values(tree).flat().find((x) => x.path === path);
  const sheet = path === SHEET;
  return {
    path,
    name: path.split("/").pop() ?? path,
    kind: found?.kind ?? "file",
    versioned: found ? found.status !== "unversioned" && found.status !== "ignored" : false,
    exists_on_disk: found ? found.status !== "missing" && found.status !== "deleted" : false,
    size: found?.size ?? null,
    mtime: found?.mtime ?? null,
    url: `svn://repo.internal/commerce/settlement/trunk/${path}`,
    relative_url: `^/trunk/${path}`,
    repository_root: "svn://repo.internal/commerce/settlement",
    revision: found?.revision ?? null,
    last_changed_revision: found?.commit_revision ?? null,
    last_changed_author: found?.commit_author ?? null,
    last_changed_date: found?.commit_date ?? null,
    last_message: "调整清分对账表的渠道列并补充退款额度说明",
    schedule: "normal",
    lock: found?.lock ?? null,
    props: sheet
      ? [{ name: "svn:needs-lock", value: "*" }]
      : path === "libs"
        ? [{ name: "svn:externals", value: "^/common-lib/tags/v2.4.0 vendor\n" }]
        : [],
  };
};

const renamePair: RenameCandidate = {
  missing: "docs/季度对账说明-2026Q4.docx",
  untracked: "docs/季度对账说明-终稿.docx",
  confidence: "same_content",
};

const moveRecord = (from: string, to: string) => ({ from, to, tracked: true, fix: false });
let nextSnapshot = 1;
const snapshotId = () => `mock-files-${nextSnapshot++}`;

/** Answers the "all files" commands; undefined for any other command. */
export function filesMock(cmd: string, a: Record<string, any>): unknown | Promise<unknown> {
  switch (cmd) {
    case "wc_list_dir": {
      const key = String(a.dir ?? "").replace(/^\.$/, "");
      const list = tree[key];
      if (!list) throw err("not_found", `目录不存在：${key}`);
      return list.filter((x) => a.showIgnored || x.status !== "ignored").map((x) => ({ ...x }));
    }
    case "wc_item_detail":
      return detailOf(String(a.target));
    case "svn_lock_info": {
      const target = String(a.target);
      const server = serverLocks[target];
      const local = target === "docs/清分流程.png" || mineLocked ? { owner: "linzhiyuan", comment: "改流程图" } : null;
      if (server && !local) return { path: target, state: "other", local: null, server } satisfies LockInfo;
      if (local) {
        return { path: target, state: "mine", local, server: { ...local, created: iso(day(0, 8, 47)) } } satisfies LockInfo;
      }
      return { path: target, state: "none", local: null, server: null } satisfies LockInfo;
    }
    case "svn_lock": {
      const done: string[] = [];
      const failed: LockOutcome["failed"] = [];
      for (const t of a.targets as string[]) {
        const held = serverLocks[t];
        if (held && !a.force) {
          failed.push({ path: t, error: err("locked_by_other", `${t} 已被 ${held.owner} 锁定`, { owner: held.owner, comment: held.comment, target: t }) });
        } else {
          done.push(t);
          mineLocked = true;
        }
      }
      if (!done.length && failed.length) throw failed[0].error;
      return { done, failed } satisfies LockOutcome;
    }
    case "svn_unlock":
      mineLocked = false;
      return { done: a.targets, failed: [] } satisfies LockOutcome;
    case "svn_ignore_preview":
    case "svn_ignore": {
      const names = (a.targets as string[]).map((t) => {
        const last = t.split("/").pop() ?? t;
        return a.mode === "pattern" ? `*.${last.split(".").pop()}` : last;
      });
      const changes: IgnoreChange[] = [{ dir: ".", before: "build\n*.log\n", after: `build\n*.log\n${names.join("\n")}\n`, added: names, removed: [] }];
      return cmd === "svn_ignore_preview" ? changes : { changes, snapshot_id: snapshotId() };
    }
    case "svn_unignore":
      if (String(a.target).endsWith(".log")) {
        throw err("pattern_match", "被通配规则 *.log 忽略的，没有单独的一行可以取消", { target: a.target, patterns: ["*.log"] });
      }
      return { changes: [{ dir: ".", before: "build\n*.log\n", after: "*.log\n", added: [], removed: ["build"] }], snapshot_id: snapshotId() };
    case "svn_move": {
      if (String(a.to).split("/").pop() === "README.md") throw err("target_exists", `${a.to} 已经存在`, { target: a.to });
      return { snapshot_id: snapshotId(), moved: [moveRecord(a.from, a.to)] } satisfies MoveResult;
    }
    case "svn_move_many":
      return {
        snapshot_id: snapshotId(),
        moved: (a.sources as string[]).map((s) => moveRecord(s, `${a.destDir === "." ? "" : `${a.destDir}/`}${s.split("/").pop()}`)),
      } satisfies MoveResult;
    case "svn_delete": {
      if (!a.force && !a.keepLocal && (a.targets as string[]).includes("README.md")) {
        throw err("needs_force", "删除会丢掉还没有提交的改动或没有纳入版本管理的文件", { items: [{ path: "README.md", status: "modified" }] });
      }
      return { snapshot_id: snapshotId(), deleted: a.targets };
    }
    case "svn_file_op_undo":
      return { restored: 1, failed: [] } satisfies FileOpUndoResult;
    case "svn_rename_candidates":
      return [renamePair];
    case "svn_fix_rename":
      return { snapshot_id: snapshotId(), moved: [{ from: a.missing, to: a.untracked, tracked: true, fix: true }] } satisfies MoveResult;
    case "svn_prop_set":
    case "svn_prop_delete":
      if (cmd === "svn_prop_set" && a.name === "svn:eol-style" && !["native", "LF", "CRLF", "CR"].includes(a.value)) {
        throw err("invalid_value", "svn:eol-style 只能是 native、LF、CRLF 或 CR", { target: a.target });
      }
      return { snapshot_id: snapshotId() };
    default:
      return undefined;
  }
}
