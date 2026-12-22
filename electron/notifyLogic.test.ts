import assert from "node:assert/strict";
import { test } from "node:test";
import { addOwn, addUp, backoffMs, editedUrl, inRepo, madeRevision, ownRevisions, mergeNotifyPrefs, onlyAccount, overlapOf, parseState, runRound, systemNotes, POLL_MS, type Backoff, type Commit, type NotifyIo, type NotifyState } from "./notifyLogic.ts";

const ROOT = "svn://repo.internal/commerce";
const URL_A = `${ROOT}/a/trunk`;
const prefs = { enabled: true, only_overlap: false, off: [] as string[] };
const commit = (revision: number, author = "陈思琪", message = "改一下", paths: string[] = []): Commit => ({ revision, author, message, date: "2026-12-21T10:00:00Z", changed_paths: paths.map((path) => ({ path })) });

function world() {
  const w = {
    log: {} as Record<string, Commit[]>,
    urls: { "/a": URL_A, "/a2": URL_A, "/b": `${ROOT}/b/trunk` } as Record<string, string>,
    rev: { "/a": 10, "/a2": 12, "/b": 10 } as Record<string, number>,
    asked: [] as string[],
    fail: false,
    busy: new Set<string>(),
    editing: false,
    changed: [] as string[],
    changedIn: {} as Record<string, string[]>,
    accounts: [] as { server: string; username: string }[],
    now: 0,
  };
  const io: NotifyIo = {
    info: async (p) => ({ url: w.urls[p], root: ROOT, revision: w.rev[p] }),
    incoming: async (p) => {
      w.asked.push(p);
      if (w.fail) throw new Error("offline");
      return (w.log[w.urls[p]] ?? []).filter((c) => c.revision > w.rev[p]);
    },
    changed: async (p) => w.changedIn[p] ?? w.changed,
    accounts: async () => w.accounts,
    busy: (p) => w.busy.has(p),
    editing: () => w.editing,
    now: () => w.now,
  };
  const state: NotifyState = parseState(null);
  const backoff = new Map<string, Backoff>();
  const wcs = (...paths: string[]) => paths.map((path) => ({ path, name: path.slice(1) }));
  const round = (paths = ["/a"], p = prefs, force = false) => runRound(wcs(...paths), p, state, backoff, io, { force });
  return { w, state, round };
}

test("master switch off: nothing is asked and the marks are dropped", async () => {
  const { w, state, round } = world();
  await round();
  w.asked = [];
  assert.deepEqual(await round(["/a"], { ...prefs, enabled: false }), []);
  assert.deepEqual(w.asked, []);
  assert.deepEqual(state.marks, {});
});

test("starting point: old commits are not news, later ones are told once, also after a restart", async () => {
  const { w, state, round } = world();
  w.log[URL_A] = [commit(11), commit(12)];
  assert.deepEqual(await round(), []);
  w.log[URL_A].push(commit(13, "周明浩", "新的"));
  const [item] = await round();
  assert.equal(item.count, 1);
  assert.equal(item.revision, 13);
  assert.deepEqual(await round(), []);
  const reloaded = parseState(JSON.parse(JSON.stringify(state)));
  assert.equal(reloaded.marks["/a"].rev, 13);
});

test("unticked and newly ticked copies, switched address", async () => {
  const { w, state, round } = world();
  await round(["/a", "/b"], { ...prefs, off: ["/b"] });
  assert.equal(state.marks["/b"], undefined);
  w.log[w.urls["/b"]] = [commit(11)];
  assert.deepEqual(await round(["/a", "/b"]), []);
  w.urls["/a"] = `${ROOT}/a/branches/x`;
  w.log[w.urls["/a"]] = [commit(20)];
  assert.deepEqual(await round(), []);
});

test("one address is asked once, through the copy furthest behind, and gives one item", async () => {
  const { w, round } = world();
  await round(["/a2", "/a"]);
  w.asked = [];
  w.log[URL_A] = [commit(13), commit(14)];
  const items = await round(["/a2", "/a"]);
  assert.deepEqual(w.asked, ["/a"]);
  assert.equal(items.length, 1);
  assert.equal(items[0].count, 2);
});

test("own commits: recorded revisions and the only saved account of the server", async () => {
  const { w, state, round } = world();
  await round();
  addOwn(state, ROOT, 11);
  w.accounts = [{ server: "svn://repo.internal:3690", username: "林致远" }];
  w.log[URL_A] = [commit(11, "别名"), commit(12, "林致远")];
  assert.deepEqual(await round(), []);
  w.log[URL_A].push(commit(13, "林致远"), commit(14, "陈思琪"));
  assert.equal((await round())[0].count, 1);
  // Two accounts for one server: cannot tell, so it is told.
  w.accounts.push({ server: "svn://repo.internal", username: "另一个" });
  w.log[URL_A].push(commit(15, "林致远"));
  assert.equal((await round())[0].count, 1);
  assert.equal(onlyAccount("https://h.example/x", [{ server: "https://h.example:443", username: "u" }]), "u");
  assert.equal(onlyAccount("https://h.example:8443/x", [{ server: "https://h.example:443", username: "u" }]), "");
});

test("only overlapping: silent unless a changed file is touched", async () => {
  const { w, round } = world();
  const only = { ...prefs, only_overlap: true };
  await round(["/a"], only);
  w.changed = ["src/A.java"];
  w.log[URL_A] = [commit(11, "陈", "x", ["/a/trunk/src/B.java"])];
  assert.deepEqual(await round(["/a"], only), []);
  w.log[URL_A].push(commit(12, "周", "y", ["/a/trunk/src/A.java"]), commit(13, "陈", "z", ["/a/trunk/src/B.java"]));
  const [item] = await round(["/a"], only);
  assert.deepEqual(item.overlap, ["src/A.java"]);
  assert.equal(item.overlapBy?.author, "周");
  assert.deepEqual(overlapOf(commit(1, "a", "", ["/a/中 文/f"]), `${ROOT}/a/%E4%B8%AD%20%E6%96%87`, ROOT, ["f"]), ["f"]);
});

test("an overlap in any copy of an address counts, and that copy is named", async () => {
  const { w, state, round } = world();
  await round(["/a", "/a2"], { ...prefs, only_overlap: true });
  assert.ok(state.marks["/a2"]);
  w.log[URL_A] = [commit(13, "周", "y", ["/a/trunk/f"])];
  w.changedIn["/a2"] = ["f"];
  const [item] = await round(["/a", "/a2"], { ...prefs, only_overlap: true });
  assert.equal(item.path, "/a2");
});

test("failures back off 5, 10, 20, 40, 60 minutes, recover, and a wake-up asks at once", async () => {
  assert.deepEqual([1, 2, 3, 4, 5, 9].map((n) => backoffMs(n) / 60_000), [5, 10, 20, 40, 60, 60]);
  const { w, round } = world();
  w.fail = true;
  const times: number[] = [];
  for (let i = 0; i < 16; i++) {
    w.asked = [];
    await round();
    if (w.asked.length) times.push(i * 5);
    w.now += POLL_MS;
  }
  assert.deepEqual(times, [0, 5, 15, 35, 75]);
  w.asked = [];
  await round(["/a"], prefs, true);
  assert.equal(w.asked.length, 1);
  w.fail = false;
  await round(["/a"], prefs, true);
  w.asked = [];
  w.now += POLL_MS;
  await round();
  assert.equal(w.asked.length, 1);
});

test("repository operations: what they change and which revision is ours", () => {
  assert.equal(editedUrl("repo_mkdir", { url: "u" }), "u");
  assert.equal(editedUrl("repo_delete", { urls: ["a", "b"] }), "a");
  assert.equal(editedUrl("repo_move", { sources: ["s"], dest: "d" }), "d");
  assert.equal(editedUrl("repo_copy", { sources: ["s"], dest: "d" }), "d");
  assert.equal(editedUrl("branch_create", { path: "/wc", toUrl: "t" }), "t");
  assert.equal(editedUrl("svn_update", { url: "u" }), null);
  assert.equal(editedUrl("toString", {}), null);
  for (const m of ["svn_commit", "repo_mkdir", "repo_delete", "repo_copy", "repo_move", "repo_restore_deleted", "svn_import", "branch_create"]) assert.equal(madeRevision(m, { revision: 7 }), 7);
  assert.equal(madeRevision("svn_update", { revision: 7 }), null);
});

test("a URL belongs to a repository at a directory boundary, however it is escaped", () => {
  assert.ok(inRepo("svn://Repo.internal:3690/commerce/a", ROOT));
  assert.ok(inRepo("https://u@h.example/svn/%E4%B8%AD%20x/trunk/", "https://h.example:443/svn/中 x"));
  assert.ok(inRepo("file:///srv/repo/branches/b", "file:///srv/repo"));
  assert.ok(!inRepo("svn://repo.internal/commerce-2/a", ROOT));
  assert.ok(!inRepo("svn://other/commerce/a", ROOT));
  const state = parseState(null);
  addOwn(state, `${ROOT}/a/branches/x`, 11);
  addOwn(state, ROOT, 12);
  addOwn(state, "svn://repo.internal/commerce-2/a", 13);
  assert.deepEqual([...ownRevisions(state, ROOT)].sort(), [11, 12]);
});

test("a branch made by this app is not news, and is not taken for someone else's while it runs", async () => {
  const { w, state, round } = world();
  await round();
  w.log[URL_A] = [commit(11)];
  w.editing = true;
  assert.deepEqual(await round(), []);
  assert.equal(state.marks["/a"].rev, 10);
  w.editing = false;
  addOwn(state, `${ROOT}/a/tags/v1`, 11);
  assert.deepEqual(await round(), []);
  assert.equal(state.marks["/a"].rev, 11);
});

test("a copy being updated or committed is left alone", async () => {
  const { w, round } = world();
  w.busy.add("/a");
  await round();
  assert.deepEqual(w.asked, []);
});

test("wording and merging of system notifications", async () => {
  const item = (name: string, count: number, over: Partial<Parameters<typeof systemNotes>[0][number]> = {}) => ({ key: name, path: `/${name}`, name, count, author: "陈思琪", revision: 9, date: "", message: "改配置\n第二行", overlap: [] as string[], overlapBy: null, ...over });
  assert.deepEqual(systemNotes([item("结算", 1)]).map((n) => [n.title, n.body]), [["结算 有 1 个新提交", "陈思琪：改配置"]]);
  assert.equal(systemNotes([item("结算", 137)])[0].body, "最新由 陈思琪 提交：改配置");
  assert.equal(systemNotes([item("结算", 1, { message: "  " })])[0].body, "陈思琪 提交了 r9（无提交说明）");
  const long = systemNotes([item("很长".repeat(20), 137, { message: "说".repeat(200) })])[0];
  assert.equal(long.title, `${"很长".repeat(10)}… 有 137 个新提交`);
  assert.ok(long.body.endsWith(`${"说".repeat(60)}…`));
  const five = systemNotes([item("一", 1), item("二", 5), item("三", 2), item("四", 1, { overlap: ["a/b.java"], overlapBy: { author: "周", revision: 9, message: "" } }), item("五", 1)]);
  assert.equal(five.length, 4);
  assert.equal(five[0].title, "四 有 1 个新提交（涉及你改过的文件）");
  assert.equal(five[0].body, "周 改到了 b.java（r9，无提交说明）");
  assert.deepEqual([five[3].title, five[3].body], ["另有 2 个工作副本也有新提交", "一、五共 2 条，点击查看"]);
  assert.equal(addUp(item("一", 2), item("一", 3)).count, 5);
});

test("notify prefs: defaults survive wrong values", () => {
  const base = { enabled: false, only_overlap: false, off: [] };
  assert.deepEqual(mergeNotifyPrefs(base, { enabled: true, off: ["/a", 3] }), { ...base, enabled: true, off: ["/a"] });
  assert.deepEqual(mergeNotifyPrefs(base, { enabled: "yes" }), base);
});
