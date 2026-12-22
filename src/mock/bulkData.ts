// Demo data of 批量导入账号 and 复制权限. A small stand-in for core/src/server/{bulk_users,copy_perms}.rs.
// `?bulk=rules` gives team-docs rules of its own (`norules`: only a target has some); `changed` also
// makes the first apply find the file changed, `locked` also locks the first target.
import type { AuthzRule, CopyChange, CopyPreview, UserImportPreview, UserImportRow, UserImportResult, UsersOverview } from "../api/types";
import { peopleMock, users as peopleUsers } from "./peopleMock";
import { lineDiff, live, parseAuthz, serverMock, writeAuthz } from "./serverData";

const flavour = new URLSearchParams(window.location.search).get("bulk");
let changedOnce = false;
const fail = (kind: string, message: string) => ({ kind, code: null, message });

if (flavour) {
  const target = "[settle-sandbox:/]\nlin.zy = r\n";
  live.authz += flavour === "norules" ? `\n${target}` : `\n[team-docs:/]\nlin.zy = rw\n\n[team-docs:/trunk]\n@ci = r\n\n${target}`;
  live.repos.push({ ...live.repos[0], name: "sandbox-mock-bank" });
}

const HEADS: Record<string, "name" | "password" | "groups" | "note"> = { 用户名: "name", 账号: "name", username: "name", 密码: "password", password: "password", 组: "groups", 用户组: "groups", 备注: "note" };

function overview(node: string): { list: UsersOverview; push: (name: string, groups: string[]) => void } {
  const demo = peopleMock("users_list", { node }, () => {}) as UsersOverview | undefined;
  if (demo) return { list: demo, push: (name, groups) => void peopleUsers.push({ name, groups, disabled: false }) };
  const live = serverMock("users_list", { node }) as UsersOverview;
  return { list: live, push: (name, groups) => void live.users.push({ name, groups, disabled: false }) };
}

function parse(text: string) {
  const lines = text.replace(/^\ufeff/, "").split(/\r?\n/);
  if (lines.filter((l) => l.trim()).length > 2001) throw fail("invalid_value", "行数太多：一次最多 2000 个用户");
  const delimiter = text.includes("\t") ? "\t" : ",";
  const cells = lines.map((l, i) => ({ line: i + 1, cells: l.split(delimiter).map((c) => c.replace(/^"(.*)"$/, "$1")) })).filter((r) => r.cells.some((c) => c.trim()));
  const titled = !!cells[0]?.cells.some((c) => HEADS[c.trim()] === "name");
  const columns = titled ? cells[0].cells.map((c) => HEADS[c.trim()]) : (["name", "password", "groups", "note"] as const);
  const ignored = titled ? cells[0].cells.filter((c) => c.trim() && !HEADS[c.trim()]) : [];
  const rows = cells.slice(titled ? 1 : 0).map((r) => {
    const get = (k: string) => r.cells[(columns as readonly (string | undefined)[]).indexOf(k)] ?? "";
    return { line: r.line, name: get("name").trim(), password: get("password"), groups: get("groups").split(/[;；\s]+/).filter(Boolean), note: get("note").trim() };
  });
  return { rows, has_header: titled, ignored_columns: ignored };
}

function preview(node: string, text: string): UserImportPreview {
  const file = parse(text);
  const { list } = overview(node);
  const have = new Map(list.users.map((u) => [u.name.toLowerCase(), u]));
  const seen = new Set<string>();
  const counts = { new: 0, existing: 0, invalid: 0, duplicate: 0 };
  const rows = file.rows.map((r): UserImportRow => {
    const old = have.get(r.name.toLowerCase());
    const bad = !r.name ? "没有用户名" : !/^[A-Za-z0-9][A-Za-z0-9._@-]*$/.test(r.name) ? "用户名只能用字母、数字和 . _ @ -，并以字母或数字开头" : r.note.length > 100 ? "备注最多 100 个字" : null;
    const status = bad ? "invalid" : seen.has(r.name.toLowerCase()) ? "duplicate" : old ? "existing" : "new";
    if (!bad) seen.add(r.name.toLowerCase());
    counts[status]++;
    return {
      line: r.line,
      name: /\s/.test(r.name) ? "" : r.name,
      status,
      reason: bad ?? (status === "duplicate" ? "文件里前面已经有这个用户名，这一行不导入" : null),
      password: status === "new" ? (r.password.trim() ? "given" : "generate") : null,
      groups: bad ? [] : r.groups,
      add_groups: status === "existing" ? r.groups.filter((g) => !old!.groups.includes(g)) : [],
      note: bad ? "" : r.note,
      add_note: status === "existing" && !!r.note,
      disabled: status === "existing" && old!.disabled,
    };
  });
  const known = new Set(list.groups.map((g) => g.name));
  const missing = (gs: string[]) => [...new Set(gs.filter((g) => !known.has(g)))];
  const new_groups = missing(rows.filter((r) => r.status === "new").flatMap((r) => r.groups));
  return {
    rows,
    counts,
    has_header: file.has_header,
    ignored_columns: file.ignored_columns,
    new_groups,
    new_groups_for_existing: missing(rows.flatMap((r) => r.add_groups)).filter((g) => !new_groups.includes(g)),
    passwd_sha256: "p1",
    authz_sha256: "a1",
    authz_errors: [],
    sasl_repos: ["kms-key-rotation"],
    max_rows: 2000,
    max_bytes: 512 * 1024,
  };
}

function apply(a: Record<string, any>): UserImportResult {
  if (flavour === "changed" && !changedOnce) {
    changedOnce = true;
    throw fail("authz_changed", "账号或权限文件在预览之后被改过了。请重新预览，再导入。");
  }
  const p = preview(a.node, a.text);
  const source = new Map(parse(a.text).rows.map((r) => [r.line, r]));
  const { push } = overview(a.node);
  const created = p.rows
    .filter((r) => r.status === "new")
    .map((r, i) => ({ line: r.line, name: r.name, password: source.get(r.line)!.password || `Kp7ruXe29qLm${String(i).padStart(4, "0")}`, generated: r.password === "generate", groups: r.groups }));
  created.forEach((c) => push(c.name, c.groups));
  const add = a.existing === "add";
  return {
    created,
    existing: p.rows
      .filter((r) => r.status === "existing")
      .map((r) => ({ line: r.line, name: r.name, action: !add ? "skipped" : r.add_groups.length || r.add_note ? "updated" : "unchanged", added_groups: add ? r.add_groups : [], added_note: add && r.add_note, disabled: r.disabled })),
    skipped_invalid: p.rows.filter((r) => r.status === "invalid").map((r) => r.line),
    skipped_duplicate: p.rows.filter((r) => r.status === "duplicate").map((r) => r.line),
    groups_created: [...p.new_groups, ...(add ? p.new_groups_for_existing : [])],
    sasl_repos: p.sasl_repos,
  };
}

function copyPreview(a: Record<string, any>): CopyPreview {
  const snap = serverMock("authz_get", { node: a.node }) as { text: string; sha256: string };
  const usedBy = overview(a.node).list.authz.used_by;
  const parsed = parseAuthz(snap.text);
  const own = (repo: string) => parsed.sections.filter((s) => s.repo === repo && s.rules.length);
  const source = own(a.source);
  const targets = (a.targets as string[]).map((repo, i) => {
    const changes: CopyChange[] = [];
    const paths = new Set([...source.map((s) => s.path), ...(a.mode === "replace" ? own(repo).map((s) => s.path) : [])]);
    const cleared = a.mode === "replace" && !source.length && own(repo).length > 0;
    for (const path of paths) {
      const from = source.find((s) => s.path === path)?.rules ?? [];
      let sec = parsed.sections.find((s) => s.repo === repo && s.path === path);
      const before: AuthzRule[] = sec?.rules ?? [];
      let after = [...from];
      if (a.mode === "merge") {
        after = before.map((r) => (a.prefer === "source" ? (from.find((f) => f.principal === r.principal) ?? r) : r));
        after.push(...from.filter((f) => !before.some((r) => r.principal === f.principal)));
      }
      for (const name of new Set([...before, ...after].map((r) => r.principal))) {
        const x = before.find((r) => r.principal === name)?.access ?? null;
        const y = after.find((r) => r.principal === name)?.access ?? null;
        if (x !== y) changes.push({ path, principal: name, kind: x === null ? "added" : y === null ? "removed" : "modified", before: x, after: y });
      }
      if (!sec) parsed.sections.push((sec = { repo, path, rules: [], line: 0 } as (typeof parsed.sections)[number]));
      sec.rules = after;
    }
    parsed.sections = parsed.sections.filter((s) => s.repo !== repo || s.rules.length);
    return { repo, uses_authz: usedBy.includes(repo), changes, missing_paths: source.map((s) => s.path).filter((p) => p !== "/").slice(0, i === 0 ? 1 : 0), cleared, locked: flavour === "locked" && i === 0 && a.targets.length > 1 };
  });
  const changed = targets.some((t) => t.changes.length);
  const text = changed ? writeAuthz(parsed) : snap.text;
  const locked = targets.filter((t) => t.locked).map((t) => t.repo);
  return {
    source: a.source,
    mode: a.mode,
    prefer: a.prefer,
    source_has_rules: source.length > 0,
    shared_sections: [],
    targets,
    needs_confirm_clear: targets.some((t) => t.cleared),
    case_mismatch_sections: [],
    base_sha256: snap.sha256,
    text,
    changed,
    diff: lineDiff(snap.text, text),
    errors: [],
    validate_output: null,
    valid: true,
    locked_out: locked.length > 0,
    locked_repos: locked,
    changed_since_read: false,
    current_sha256: snap.sha256,
    new_sha256: `${snap.sha256}+`,
    parsed,
  };
}

/** The answer of a method, or `undefined` when this file does not handle it. */
export function bulkMock(cmd: string, a: Record<string, any>): unknown {
  switch (cmd) {
    case "users_import_preview":
      return preview(a.node, a.text);
    case "users_import_apply":
      return new Promise((r) => window.setTimeout(r, 150)).then(() => apply(a));
    case "authz_copy_preview":
      return copyPreview(a);
    case "authz_copy_apply": {
      if (flavour === "changed" && !changedOnce) {
        changedOnce = true;
        throw fail("authz_changed", "权限文件在预览之后被改过了。请重新预览，再复制。");
      }
      const p = copyPreview(a);
      if (p.needs_confirm_clear && !a.confirmClear) throw fail("confirm_mismatch", "来源仓库没有自己的规则，替换会清空目标仓库的规则。需要另外确认。");
      return Promise.resolve(serverMock("authz_save", { node: a.node, text: p.text })).then((s) => ({ ...(s as object), targets: p.targets }));
    }
  }
  return undefined;
}
