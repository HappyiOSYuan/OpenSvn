// Helpers of the access and history screens (working copy format, certificates, ssh, history cache, issue links).
import type { BugtraqMatch, BugtraqRule, CommandError } from "../api/types";

/** The svn versions a working copy format number belongs to. */
export function svnOfFormat(format: number | null | undefined): string {
  if (format == null) return "";
  if (format <= 12) return "1.6 及更早";
  if (format === 29) return "1.7";
  if (format >= 31) return "1.8 到 1.14";
  return "";
}

/** "svn 1.7" / "svn 1.8 到 1.14"; empty when unknown. */
export const svnLabel = (v: string | null | undefined) => (v ? `svn ${v}` : "");

/** `(format 29)` and `client version '1.14.5` out of an svn error text. */
export function formatFromText(text: string): { format: number | null; client: string | null } {
  const f = /\(format (\d+)\)/.exec(text);
  const c = /client version '(\d+\.\d+\.\d+)/.exec(text);
  return { format: f ? Number(f[1]) : null, client: c ? c[1] : null };
}

/** The server a certificate belongs to, without the scheme: `svn-sec.example.cn:443` -> host. */
export function hostOf(server: string): string {
  return server.replace(/^[a-z+]+:\/\//i, "").replace(/\/.*$/, "");
}

export function fileName(path: string): string {
  return path.replace(/[/\\]+$/, "").split(/[/\\]/).pop() ?? path;
}
export function dirName(path: string): string {
  const s = path.replace(/[/\\]+$/, "");
  const i = Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\"));
  return i > 0 ? s.slice(0, i) : "";
}

/** "2026-11-30" out of "2026-11-30T09:00:00Z". */
export const dayOf = (iso: string | null | undefined) => (iso ?? "").slice(0, 10);

/** The user name and host of an svn+ssh address: `svn+ssh://user@host:2222/path`. */
export function parseSshUrl(url: string): { user: string; host: string; port: number | null; path: string } | null {
  const m = /^svn\+ssh:\/\/(?:([^@/]+)@)?([^/:]+)(?::(\d+))?(\/.*)?$/i.exec(url.trim());
  if (!m) return null;
  return { user: m[1] ?? "", host: m[2], port: m[3] ? Number(m[3]) : null, path: m[4] ?? "" };
}

/** "SHA256:abcd…" as OpenSSH prints it. */
export const fpText = (f: { algo: string; sha256: string }) => `${f.algo ? `${f.algo} ` : ""}SHA256:${f.sha256}`;

/** Bytes as "9.6 MB". */
export function mb(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

/** "3 分钟前" for a cache update time. */
export function agoText(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return "";
  const t = new Date(iso).getTime();
  if (Number.isNaN(t)) return "";
  const s = Math.max(0, Math.round((now - t) / 1000));
  if (s < 60) return "刚刚";
  if (s < 3600) return `${Math.round(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.round(s / 3600)} 小时前`;
  return `${Math.round(s / 86400)} 天前`;
}

/** The text of a segment of a message: plain, an issue link, and (independent of that) a search hit. */
export interface Seg {
  text: string;
  link?: BugtraqMatch;
  hit?: boolean;
}

/** Cut `text` at the issue matches and then at every case-insensitive occurrence of `query`. */
export function segments(text: string, matches: BugtraqMatch[] | undefined, query: string): Seg[] {
  const cuts: { text: string; link?: BugtraqMatch }[] = [];
  let at = 0;
  for (const m of [...(matches ?? [])].sort((a, b) => a.start - b.start)) {
    if (m.start < at || m.end > text.length) continue;
    if (m.start > at) cuts.push({ text: text.slice(at, m.start) });
    cuts.push({ text: text.slice(m.start, m.end), link: m });
    at = m.end;
  }
  if (at < text.length) cuts.push({ text: text.slice(at) });
  const q = query.trim().toLowerCase();
  if (!q) return cuts;
  const out: Seg[] = [];
  for (const c of cuts) {
    const low = c.text.toLowerCase();
    let i = 0;
    for (;;) {
      const j = low.indexOf(q, i);
      if (j < 0) break;
      if (j > i) out.push({ text: c.text.slice(i, j), link: c.link });
      out.push({ text: c.text.slice(j, j + q.length), link: c.link, hit: true });
      i = j + q.length;
    }
    if (i < c.text.length) out.push({ text: c.text.slice(i), link: c.link });
  }
  return out;
}

export const ruleKey = (r: BugtraqRule | null | undefined) => (r ? `${r.url}\n${r.logregex.join("\n")}` : "");

/** A short text for a failed ssh step: used in the status pod. */
export function sshShort(err: CommandError): string {
  switch (err.kind) {
    case "ssh_host_unknown":
      return "还没有信任这台主机";
    case "ssh_host_changed":
      return "主机指纹和上次不一样";
    case "ssh_no_key":
      return "这台电脑上还没有 ssh 密钥";
    case "ssh_key_locked":
      return "密钥有口令，ssh 在后台用不了";
    case "ssh_auth_failed":
      return "服务器没有接受你的密钥";
    default:
      return "连不上服务器";
  }
}

export const isSshKind = (k: string) => ["ssh_host_unknown", "ssh_host_changed", "ssh_no_key", "ssh_key_locked", "ssh_auth_failed", "ssh_unreachable"].includes(k);
