// Sample snapshots for the time machine (demo mode). Same timeline as the design mockups: the
// settlement-center working copy, 14:05 update to r4824, 14:30 revert of 3 files, ...
import type {
  DiffFile,
  RestoreFileResult,
  RestoreResult,
  SnapshotDetail,
  SnapshotFile,
  SnapshotSummary,
  SnapshotUsage,
  UndoUpdateResult,
} from "../api/types";
import * as fx from "./fixtures";

const SVC = "src/modules/settlement/service";
const F_FEE = `${SVC}/SettlementFeeCalculator.java`;
const F_YML = "src/main/resources/application-prod.yml";
const F_CTRL = "src/modules/settlement/web/SettlementController.java";
const F_POM = "pom.xml";
const F_TABLE = `${SVC}/FeeRateTable.java`;
const F_BATCH = `${SVC}/SettleBatchService.java`;
const F_LOG = "tmp/settlement-debug-1217.log";
const F_CSV = "tmp/RefundTmpExport-old.csv";
const F_LEGACY = "src/modules/settlement/legacy/LegacyRefundNotifier.java";
const F_RETRY = "src/modules/settlement/service/RefundRetryPolicy.java";
const F_DUMP = "tmp/settle-dump-1219.hprof";

export interface MockSnapshot extends SnapshotDetail {}

function at(h: number, m: number, daysAgo = 0): number {
  const d = new Date(fx.refNow());
  d.setDate(d.getDate() - daysAgo);
  d.setHours(h, m, 0, 0);
  return d.getTime();
}

function file(path: string, over: Partial<SnapshotFile> = {}): SnapshotFile {
  return {
    path,
    node: "file",
    status_before: "modified",
    history: false,
    restore_action: "write",
    size: 14_000,
    stored: true,
    changed_later: false,
    changed_at: null,
    exists_now: true,
    current_stats: null,
    has_props: false,
    ...over,
  };
}

function snap(
  id: string,
  kind: SnapshotSummary["kind"],
  title: string,
  created_at: number,
  files: SnapshotFile[],
  over: Partial<SnapshotSummary> = {},
): MockSnapshot {
  return {
    id,
    kind,
    title,
    created_at,
    base_rev: 4824,
    files_count: files.length,
    bytes: files.reduce((sum, f) => sum + (f.stored ? f.size : 0), 0),
    changed_later_count: files.filter((f) => f.changed_later).length,
    unsaved_count: files.filter((f) => !f.stored).length,
    undoable: false,
    undone: false,
    paths: files.map((f) => f.path),
    update: null,
    files,
    ...over,
  };
}

/** The sample snapshots, newest first. `withUnsaved` adds the one with a file above 50 MB. */
export function sampleSnapshots(withUnsaved = false): MockSnapshot[] {
  const list: MockSnapshot[] = [
    snap("s1430", "revert", "还原 3 个文件", at(14, 30), [
      file(fx.F_CLEARING, { size: 18_400 }),
      file(F_CTRL, { size: 12_100 }),
      file(F_POM, { size: 11_500 }),
    ]),
    snap(
      "s1405",
      "update",
      "更新到 r4824",
      at(14, 5),
      [file(F_FEE, { size: 22_000 }), file(F_YML, { size: 14_000 })],
      { base_rev: 4821, undoable: true, update: { from_rev: 4821, to_rev: 4824, targets: ["."], local_changed: 2 } },
    ),
    snap("s1105", "delete_unversioned", "删除 2 个未跟踪文件", at(11, 5), [
      file(F_LOG, { status_before: "unversioned", restore_action: "write_untracked", size: 2_900_000, exists_now: false }),
      file(F_CSV, { status_before: "unversioned", restore_action: "write_untracked", size: 296_000, exists_now: false }),
    ]),
    snap(
      "s1042",
      "revert",
      "还原 3 个文件",
      at(10, 42),
      [
        file(fx.F_CLEARING, { size: 18_000, changed_later: true, changed_at: at(11, 20), current_stats: { added: 4, removed: 1 } }),
        file(F_TABLE, { size: 14_000 }),
        file(F_BATCH, { size: 10_000 }),
      ],
      { base_rev: 4821 },
    ),
    snap(
      "s1741",
      "tree_conflict",
      "接受服务器的删除",
      at(17, 41, 1),
      [file(F_LEGACY, { status_before: "conflicted", restore_action: "write_mine", size: 7_000, exists_now: false })],
      { base_rev: 4820 },
    ),
    snap(
      "s1730",
      "conflict",
      "整个文件用服务器的",
      at(17, 30, 1),
      [file(F_RETRY, { status_before: "conflicted", restore_action: "write_mine", size: 6_000 })],
      { base_rev: 4820 },
    ),
  ];
  if (withUnsaved) {
    list.splice(
      1,
      0,
      snap("s1512", "delete_unversioned", "删除 3 个未跟踪文件", at(15, 12), [
        file(F_DUMP, { status_before: "unversioned", restore_action: "write_untracked", size: 134_217_728, stored: false, exists_now: false }),
        file("tmp/RefundTmpExport.csv", { status_before: "unversioned", restore_action: "write_untracked", size: 312_000, exists_now: false }),
        file("tmp/settlement-debug-1218.log", { status_before: "unversioned", restore_action: "write_untracked", size: 2_900_000, exists_now: false }),
      ]),
    );
  }
  return list;
}

/** A snapshot created by an operation in the demo (revert, delete, resolve...), stamped "now". */
export function newSnapshot(
  kind: SnapshotSummary["kind"],
  title: string,
  files: { path: string; status?: string; size?: number; stored?: boolean; exists_now?: boolean; action?: SnapshotFile["restore_action"] }[],
  over: Partial<SnapshotSummary> = {},
): MockSnapshot {
  const id = `s${Date.now().toString(36)}${Math.floor(Math.random() * 1000)}`;
  const fs = files.map((f) =>
    file(f.path, {
      status_before: f.status ?? "modified",
      restore_action: f.action ?? (f.status === "unversioned" ? "write_untracked" : "write"),
      size: f.size ?? 12_000,
      stored: f.stored ?? true,
      exists_now: f.exists_now ?? true,
    }),
  );
  return snap(id, kind, title, fx.refNow().getTime() + 14.5 * 3600_000 + 60_000, fs, over);
}

export function summaryOf(s: MockSnapshot): SnapshotSummary {
  const { files: _files, ...summary } = s;
  return summary;
}

export function previewOf(s: MockSnapshot, file: string, mode: "then" | "current"): DiffFile {
  const f = s.files.find((x) => x.path === file);
  if (!f) throw { kind: "other", code: null, message: `快照里没有 ${file}` };
  if (!f.stored) throw { kind: "other", code: null, message: "这个文件没有存快照" };
  if (mode === "current") {
    return f.changed_later ? fx.genDiff(file, 4, 1) : { path: file, binary: false, too_large: null, added: 0, removed: 0, hunks: [], props: [] };
  }
  if (f.status_before === "unversioned") return fx.genDiff(file, 24, 0, true);
  return file === fx.F_CLEARING ? { ...fx.diffClearingRule, path: file } : fx.genDiff(file, 6, 2);
}

export function restoreOf(s: MockSnapshot, files: string[], choices: Record<string, string>): RestoreResult {
  const wanted = files.length ? files : s.files.map((f) => f.path);
  const results: RestoreFileResult[] = wanted.map((path) => {
    const f = s.files.find((x) => x.path === path);
    if (!f?.stored) return { path, status: "failed", message: "这个文件没有存快照" };
    if (f.changed_later && choices[path] !== "overwrite") return { path, status: "kept", message: null };
    return { path, status: "restored", message: null };
  });
  const count = (st: string) => results.filter((r) => r.status === st).length;
  const overwrote = results.some((r) => r.status === "restored" && s.files.find((x) => x.path === r.path)?.changed_later);
  return {
    files: results,
    restored: count("restored"),
    kept: count("kept"),
    failed: count("failed"),
    cancelled: false,
    new_snapshot_id: overwrote ? `s${Date.now()}` : null,
  };
}

export function undoOf(s: MockSnapshot): UndoUpdateResult {
  const files: RestoreFileResult[] = s.files.map((f) => ({ path: f.path, status: "restored", message: null }));
  return { revision: s.update?.from_rev ?? s.base_rev, files, restored: files.length, failed: 0, cancelled: false, new_snapshot_id: null };
}

export function usageOf(list: MockSnapshot[], stashes: { bytes: number }[] = []): SnapshotUsage {
  const bytes = list.reduce((sum, s) => sum + s.bytes, 0);
  const stashBytes = stashes.reduce((sum, s) => sum + s.bytes, 0);
  const path = fx.workspaces[0].path;
  return {
    total_bytes: bytes,
    total_count: list.length,
    stash_bytes: stashBytes,
    stash_count: stashes.length,
    workspaces:
      list.length || stashes.length
        ? [{ path, count: list.length, bytes, stash_count: stashes.length, stash_bytes: stashBytes }]
        : [],
  };
}
