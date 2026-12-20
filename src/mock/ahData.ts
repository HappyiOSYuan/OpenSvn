// Demo data of access and history (npm run dev:mock, ?scenario=ah-...): old working copy format, client certificates, svn+ssh,
// the history cache, the unified search and issue links. Names follow DesignMockups/access-history/ah-data.js.
import type { BugtraqManualRule, BugtraqMatch, BugtraqRule, BugtraqRules, ClientCertEntry, CommandError, HistoryCacheStatus, HistoryHit, SshInfo, SvnLogEntry } from "../api/types";
import * as fx from "./fixtures";

export const isAh = (n: string) => n.startsWith("ah-");
const sc = (n: string, ...p: string[]) => p.some((x) => n.startsWith(x));

export interface AhEnv {
  scenario: string;
  sleep: (ms: number) => Promise<unknown>;
  never: () => Promise<never>;
  emit: (event: string, payload: unknown) => Promise<void>;
  err: (kind: CommandError["kind"], message: string, extra?: Partial<CommandError>) => CommandError;
  workspacePath: string;
}

const SERVER = "https://svn.yunhe-tech.cn:8443";
const day = 86400000;
const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d+Z$/, "Z");
const now = () => fx.refNow().getTime();

let upgraded = false;
let certs: ClientCertEntry[] = [];
let cache: HistoryCacheStatus;
let manual: BugtraqManualRule | null = null;
let sshProgram: { kind: "system" | "openssh" | "tortoiseplink" | "custom"; path: string | null } = { kind: "system", path: null };
let tested = 0;

function cert(server: string, subject: string, daysLeft: number, file: string, remember = true): ClientCertEntry {
  return {
    server,
    file,
    subject,
    issuer: "Yunhe Tech Internal CA",
    not_before: iso(now() - (365 - daysLeft) * day),
    not_after: iso(now() + daysLeft * day),
    fingerprint_sha1: "3F:9A:1C:07:B2:6E:D4:58:A1:90:EE:2B:7C:41:D3:0F:86:AA:19:5C",
    remember,
    added_at: now() - 90 * day,
    days_left: daysLeft,
    expired: daysLeft < 0,
    expires_soon: daysLeft <= 14,
    file_exists: true,
    passphrase: remember ? "keychain" : "ask",
  };
}

function cacheOf(state: HistoryCacheStatus["state"], count = 0): HistoryCacheStatus {
  const head = fx.log[0].revision;
  return {
    state,
    uuid: "d1f6c0a2-5b1e-4c0d-8a1e-3b7c2e9f4a10",
    root: "https://svn.yunhe-tech.cn:8443/repos/commerce",
    last_rev: state === "none" ? 0 : head,
    head_rev: head,
    revision_count: count,
    size_bytes: count * 2300,
    updated_at: state === "none" ? null : iso(now() - 2 * 3600000),
    building: false,
  };
}

export const ahSsh = () => sshProgram;
export const ahSetSsh = (p: typeof sshProgram) => {
  sshProgram = p;
};

export function ahReset(scenario: string) {
  upgraded = false;
  manual = scenario === "ah-is-dlg" ? { format: "prefix", prefix: "OPS", regex: null, url: "https://tracker.yunhe-tech.cn/browse/%BUGID%" } : null;
  tested = 0;
  sshProgram = { kind: "system", path: null };
  certs = sc(scenario, "ah-cc-set", "ah-cc-view", "ah-cc-rm", "ah-cc-soon")
    ? [cert(SERVER, "svn.yunhe-tech.cn（林致远）", sc(scenario, "ah-cc-soon") ? 6 : 214, "/Users/linzhiyuan/Documents/证书/lin-zhiyuan.p12"), cert("https://svn.yunhe-tech.cn:9443", "测试环境（林致远）", -3, "/Users/linzhiyuan/Documents/证书/staging.pfx", false)]
    : [];
  const full = sc(scenario, "ah-hs-msg", "ah-hs-author", "ah-hs-path", "ah-hs-rev", "ah-hs-range", "ah-hs-empty", "ah-hc-pop", "ah-hc-set", "ah-hc-done");
  cache = cacheOf(full ? "complete" : "none", full ? fx.log[0].revision : 0);
  if (sc(scenario, "ah-hc-set")) cache.size_bytes = 11_100_000;
}

/** The repository's own bugtraq properties apply on these boards. */
const repoRule = (scenario: string) => sc(scenario, "ah-is-list", "ah-is-two", "ah-is-hover", "ah-is-set", "ah-is-cmt", "ah-is-warn", "ah-hs-", "ah-hc-") && !sc(scenario, "ah-is-cmt-none");
const RULE: BugtraqRule = { url: "https://tracker.yunhe-tech.cn/browse/%BUGID%", logregex: ["SETTLE-\\d+"], message: "Issue: %BUGID%", warn_if_no_issue: false };

function manualToRule(m: BugtraqManualRule): BugtraqRule {
  const url = m.url.trim();
  if (!url.includes("%BUGID%")) throw new Error("地址里要有 %BUGID%，点开时会换成问题单号");
  let re: string;
  if (m.format === "hash") re = "#\\d+";
  else if (m.format === "bracket") re = "\\[\\d+\\]";
  else if (m.format === "prefix") {
    const p = (m.prefix ?? "").trim();
    if (!p) throw new Error("前缀不能为空");
    re = `${p.toUpperCase()}-\\d+`;
  } else {
    re = (m.regex ?? "").trim();
    if (!re) throw new Error("正则不能为空");
  }
  try {
    new RegExp(re);
  } catch (e) {
    throw new Error(`正则写得不对：${(e as Error).message}`);
  }
  return { url, logregex: [re], warn_if_no_issue: false };
}

function matches(text: string, rule: BugtraqRule): BugtraqMatch[] {
  const out: BugtraqMatch[] = [];
  const enc = new TextEncoder();
  const bytes = (i: number) => enc.encode(text.slice(0, i)).length;
  const add = (start: number, s: string, id: string) =>
    out.push({ start, end: start + s.length, byte_start: bytes(start), byte_end: bytes(start + s.length), text: s, id, url: rule.url.replace("%BUGID%", id) });
  const first = new RegExp(rule.logregex[0], "gm");
  for (const m of text.matchAll(first)) {
    if (rule.logregex[1]) {
      for (const n of m[0].matchAll(new RegExp(rule.logregex[1], "g"))) add(m.index! + n.index!, n[0], n[0]);
    } else add(m.index!, m[0], m[1] ?? m[0].replace(/^[#[]|\]$/g, ""));
  }
  return out;
}

const ISSUE_BY_REV: Record<number, string> = {
  4821: "SETTLE-1295",
  4819: "SETTLE-1287",
  4816: "SETTLE-1279",
  4812: "SETTLE-1271",
  4808: "SETTLE-1266",
  4796: "SETTLE-1250",
  4785: "SETTLE-1242",
};
function withIssues(e: SvnLogEntry, scenario: string): SvnLogEntry {
  const id = ISSUE_BY_REV[e.revision];
  if (!id || !repoRule(scenario)) return e;
  return { ...e, message: e.revision === 4819 ? `${e.message}（${id}、SETTLE-1288）` : `${e.message}（${id}）` };
}
const EXPORTER = "/commerce/settlement/trunk/src/modules/settlement/report/ReconciliationReportExporter.java";
function pathsOf(e: SvnLogEntry): SvnLogEntry["changed_paths"] {
  return e.revision === 4796 || e.revision % 7 === 0 ? [{ path: EXPORTER, action: "M", kind: "file" }, ...e.changed_paths.slice(0, 2)] : e.changed_paths;
}
const logAll = (scenario: string) => fx.log.map((e) => withIssues({ ...e, changed_paths: pathsOf(e) }, scenario));

function search(a: Record<string, any>, scenario: string) {
  const q = String(a.query ?? "").trim();
  const low = q.toLowerCase();
  const rev = /^r?(\d+)$/i.exec(q);
  const fields: string[] = a.fields?.length ? a.fields : ["message", "author", "path", "revision"];
  const all = logAll(scenario);
  const range = a.range ?? {};
  const cutoff = range.since_days ? now() - Number(range.since_days) * day : null;
  const toRev = range.to_rev ? Number(range.to_rev) : null;
  const hits: HistoryHit[] = [];
  const outside: HistoryHit[] = [];
  for (const e of all) {
    const matched: HistoryHit["matched"] = [];
    const mp: string[] = [];
    if (fields.includes("message") && e.message.toLowerCase().includes(low)) matched.push("message");
    if (fields.includes("author") && e.author.toLowerCase().includes(low)) matched.push("author");
    if (fields.includes("path")) {
      for (const p of e.changed_paths) if (p.path.toLowerCase().includes(low)) mp.push(p.path.replace("/commerce/settlement/trunk/", ""));
      if (mp.length) matched.push("path");
    }
    if (fields.includes("revision") && rev && e.revision === Number(rev[1])) matched.push("revision");
    if (!matched.length) continue;
    const hit = { ...e, matched, matched_paths: mp.slice(0, 2) };
    if (toRev && e.revision > toRev) continue;
    if (cutoff && new Date(e.date).getTime() < cutoff) outside.push(hit);
    else hits.push(hit);
  }
  return { hits, outside, rev: rev ? Number(rev[1]) : null };
}

export function ahMock(cmd: string, a: Record<string, any>, env: AhEnv): unknown {
  const n = env.scenario;
  if (!isAh(n)) return undefined;
  const isMain = !a.path || a.path === env.workspacePath;
  const oldWc = sc(n, "ah-up-") && !upgraded && isMain;
  const newWc = sc(n, "ah-nw-") && isMain;
  switch (cmd) {
    // ---- A: working copy format ----
    case "wc_format_check": {
      if (oldWc) return { wc_root: a.path, format: 29, expected_format: 31, svn_version: "1.14.5", wc_svn_version: "1.7", state: "too_old" };
      if (newWc) return { wc_root: a.path, format: 33, expected_format: 31, svn_version: "1.14.5", wc_svn_version: "1.16", state: "too_new" };
      return { wc_root: a.path, format: 31, expected_format: 31, svn_version: "1.14.5", wc_svn_version: "1.14", state: "ok" };
    }
    case "svn_status":
    case "svn_info":
    case "svn_log":
    case "wc_status": {
      if (oldWc) throw env.err("wc_too_old", "svn: E155036: The working copy is too old to work with.", { wc_format: 29, expected_format: 31, wc_svn_version: "1.7", svn_version: "1.14.5" });
      if (newWc) throw env.err("wc_too_new", "svn: E155021: This client is too old to work with the working copy.", { wc_format: 33, expected_format: 31, wc_svn_version: "1.16", svn_version: "1.14.5" });
      if (cmd === "svn_log" && sc(n, "ah-is-", "ah-hs-", "ah-hc-")) {
        const t = a.target;
        let list = logAll(n);
        if (typeof t === "string" && t.includes("://") && a.before) {
          const rev = Number(a.before) - 1;
          if (a.limit === 1) return [{ revision: rev, author: "周明浩", date: iso(now() - 40 * day), message: "整理构建脚本，统一依赖版本", changed_paths: [] }];
        }
        if (a.author) list = list.filter((e) => e.author === a.author);
        if (a.search) list = list.filter((e) => e.message.includes(String(a.search)));
        if (a.sinceDays) list = list.filter((e) => new Date(e.date).getTime() >= now() - Number(a.sinceDays) * day);
        if (a.before) list = list.filter((e) => e.revision < Number(a.before));
        return list.slice(0, Number(a.limit ?? 50));
      }
      return undefined;
    }
    case "svn_upgrade":
      return (async () => {
        if (sc(n, "ah-up-fail")) {
          await env.emit("svn-progress", { op: "upgrade", line: "Upgraded 'src'", files_done: 1 });
          await env.sleep(200);
          throw env.err("locked", "svn: E155004: Working copy locked; run 'svn cleanup' first.\nsvn: E200031: sqlite[S5]: database is locked", {
            needs_old_svn_cleanup: true,
            old_svn_command: "svn cleanup",
            wc_svn_version: "1.7",
          });
        }
        for (const [i, d] of ["src", "src/modules", "src/modules/settlement", "src/modules/settlement/service", "docs"].entries()) {
          await env.emit("svn-progress", { op: "upgrade", line: `Upgraded '${d}'`, files_done: i + 1 });
          if (sc(n, "ah-up-run") && i === 2) return env.never();
          await env.sleep(sc(n, "ah-up-run") ? 40 : 320);
        }
        upgraded = true;
        return { upgraded: 5, format_before: 29, format_after: 31 };
      })();

    // ---- B: client certificates ----
    case "client_cert_list":
      return certs;
    case "client_cert_set": {
      if (sc(n, "ah-cc-badpass") && a.passphrase !== "demo-pass") throw env.err("cert_bad_passphrase", "口令不对");
      if (sc(n, "ah-cc-nokey")) throw env.err("cert_no_key", "这个文件里没有私钥");
      const e = cert(String(a.server), "svn.yunhe-tech.cn（林致远）", 214, String(a.file), !!a.remember);
      certs = [...certs.filter((c) => c.server !== e.server), e];
      return e;
    }
    case "client_cert_remove":
      certs = certs.filter((c) => c.server !== a.server);
      return null;
    case "client_cert_inspect":
      if (sc(n, "ah-cc-badpass") && a.passphrase !== "demo-pass") throw env.err("cert_bad_passphrase", "口令不对");
      return { subject: "林致远", subject_full: "CN=林致远, OU=研发中心, O=云禾科技", issuer: "Yunhe Tech Internal CA", not_before: iso(now() - 150 * day), not_after: iso(now() + 214 * day), days_left: 214, expired: false, fingerprint_sha1: "3F:9A:1C:07:B2:6E:D4:58:A1:90:EE:2B:7C:41:D3:0F:86:AA:19:5C", has_private_key: true };
    case "client_cert_unlock":
      return certs.find((c) => c.server === a.server) ?? null;
    case "client_cert_reminders":
      return sc(n, "ah-cc-soon") ? certs.filter((c) => c.expires_soon && !c.expired) : [];

    // ---- C: svn+ssh ----
    case "ssh_test": {
      if (sc(n, "ah-ssh-test")) return env.sleep(1600).then(() => env.never());
      const host = "svn.yunhe-tech.cn";
      const base = { ssh_host: host, ssh_user: "linzhiyuan", ssh_port: 22, ssh_command: `ssh -o BatchMode=yes linzhiyuan@${host} svnserve -t` };
      const fail = (kind: CommandError["kind"], output: string, extra: Partial<CommandError> = {}) => env.sleep(500).then(() => { throw env.err(kind, output.split("\n")[0], { ...base, ssh_output: output, ...extra }); });
      if (sc(n, "ah-ssh-host")) return fail("ssh_host_unknown", `The authenticity of host '${host}' can't be established.\nED25519 key fingerprint is SHA256:Hq4v1xZ0b8m9yQkR2tLw7sPaNfE3uJcD5oVgXiT6WYM.`, { fingerprint: { algo: "ED25519", sha256: "Hq4v1xZ0b8m9yQkR2tLw7sPaNfE3uJcD5oVgXiT6WYM" } });
      if (sc(n, "ah-ssh-changed")) return fail("ssh_host_changed", "@@@@@@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@@@@@@", { fingerprint: { algo: "ED25519", sha256: "Zt8wQ2mYk0dLr5nVbHcX1jPaGfE7uSoI4eTgWiN6AyB" }, old_fingerprint: { algo: "ED25519", sha256: "Hq4v1xZ0b8m9yQkR2tLw7sPaNfE3uJcD5oVgXiT6WYM" } });
      if (sc(n, "ah-ssh-nokey")) return fail("ssh_no_key", `linzhiyuan@${host}: Permission denied (publickey).`, { key_files: [] });
      if (sc(n, "ah-ssh-denied")) return fail("ssh_auth_failed", `linzhiyuan@${host}: Permission denied (publickey).`, { key_files: ["/Users/linzhiyuan/.ssh/id_ed25519"] });
      if (sc(n, "ah-ssh-agent")) return fail("ssh_key_locked", `Enter passphrase for key '/Users/linzhiyuan/.ssh/id_ed25519':\nlinzhiyuan@${host}: Permission denied (publickey).`, { key_files: ["/Users/linzhiyuan/.ssh/id_ed25519"] });
      if (sc(n, "ah-ssh-fail")) return fail("ssh_unreachable", `ssh: connect to host ${host} port 22: Operation timed out`);
      tested++;
      return env.sleep(700).then(() => ({ ok: true, host, user: "linzhiyuan", port: 22, command: base.ssh_command, key_used: "/Users/linzhiyuan/.ssh/id_ed25519", keys_tried: ["/Users/linzhiyuan/.ssh/id_ed25519"] }));
    }
    case "ssh_trust_host":
      return env.sleep(300).then(() => ({ state: "trusted", fingerprint: { algo: "ED25519", sha256: String(a.fingerprint).replace(/^SHA256:/, "") } }));
    case "ssh_info":
      return { program: sshProgram, executable: sshProgram.path ?? "/usr/bin/ssh", found: true, keys: [{ path: "/Users/linzhiyuan/.ssh/id_ed25519", encrypted: false }], agent_has_keys: true, known_hosts: "/Users/linzhiyuan/.ssh/known_hosts" } satisfies SshInfo;

    // ---- D: history cache and search ----
    case "history_cache_status":
      return cache;
    case "history_cache_list":
      return cache.state === "none" ? [] : [cache];
    case "history_cache_build":
    case "history_cache_update":
    case "history_cache_rebuild":
      return (async () => {
        const total = fx.log[0].revision;
        if (cmd === "history_cache_update" && cache.state === "complete") return cache;
        const steps = 10;
        for (let i = 1; i <= steps; i++) {
          const done = Math.round((total * i) / steps);
          cache = { ...cache, state: "partial", last_rev: done, revision_count: done, size_bytes: done * 2300, building: true };
          await env.emit("history-cache-progress", { path: a.path, uuid: cache.uuid, done, total });
          if (sc(n, "ah-hc-run") && i === 4) return env.never();
          await env.sleep(sc(n, "ah-hc-run") ? 20 : 380);
        }
        cache = cacheOf("complete", total);
        return cache;
      })();
    case "history_cache_clear":
      cache = cacheOf("none");
      return 1;
    case "history_search":
      return (async () => {
        const q = String(a.query ?? "");
        const { hits, outside, rev } = search(a, n);
        const fromCache = cache.state === "complete";
        const head = fx.log[0].revision;
        if (fromCache) {
          await env.sleep(120);
          return { source: "cache", hits: hits.slice(a.offset ?? 0, (a.offset ?? 0) + (a.limit ?? 50)), total: hits.length, outside_range: outside.length, complete: true, scanned_rev: null, scanned: 0, found: hits.length, elapsed_ms: 8, cache, revision_query: rev };
        }
        // On the server: newest first, in batches while the log is read.
        const batches = 4;
        const per = Math.ceil(hits.length / batches) || 1;
        for (let i = 0; i < batches; i++) {
          const slice = hits.slice(i * per, (i + 1) * per);
          const scannedRev = Math.round(head - ((head - 4400) * (i + 1)) / (batches + 2));
          await env.emit("history-search-batch", { search_id: a.searchId, hits: slice, scanned_rev: scannedRev, scanned: (i + 1) * 20, found: Math.min(hits.length, (i + 1) * per) });
          if (sc(n, "ah-hs-scan") && i === 1) return env.never();
          await env.sleep(450);
        }
        void q;
        return { source: "server", hits, total: null, outside_range: null, complete: true, scanned_rev: 4400, scanned: 130, found: hits.length, elapsed_ms: 6200, cache, revision_query: rev };
      })();

    // ---- E: issue links ----
    case "bugtraq_rules": {
      const base = { ...RULE, warn_if_no_issue: sc(n, "ah-is-warn") };
      const repo = repoRule(n) ? { ...base, set_on: "." } : null;
      const rule = repo ? base : manual ? manualToRule(manual) : null;
      return { source: repo ? "repo" : manual ? "manual" : "none", rule, repo, manual, error: null } satisfies BugtraqRules;
    }
    case "bugtraq_manual_set":
      manualToRule(a.rule);
      manual = a.rule;
      return ahMock("bugtraq_rules", { path: a.path }, env);
    case "bugtraq_manual_remove":
      manual = null;
      return null;
    case "bugtraq_match":
      return matches(String(a.text ?? ""), a.rules);
    case "bugtraq_validate": {
      if (a.manual) {
        try {
          return manualToRule(a.manual);
        } catch (e) {
          throw env.err("invalid_value", (e as Error).message);
        }
      }
      return a.rules;
    }
    default:
      void tested;
      return undefined;
  }
}
