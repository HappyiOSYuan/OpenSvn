import { t } from "../i18n/core.ts";
// The SSH host box of a remote node: people paste repository addresses or `user@host:port` into it.
export interface HostInput {
  host: string;
  user?: string;
  port?: string;
  /** Why this cannot be connected to; then `host` is not to be used. */
  problem?: string;
  /** A repository address a working copy could use instead. */
  checkoutUrl?: string;
}

const hostHint = () => t("这里要填服务器的 SSH 主机，例如 10.20.8.14 或 svn.example.com");

export function parseHost(raw: string): HostInput {
  let text = raw.trim();
  const bad = (problem: string, checkoutUrl?: string): HostInput => ({ host: text, problem, checkoutUrl });
  if (!text) return { host: "" };
  const scheme = text.match(/^([a-z][a-z0-9+.-]*):\/\//i);
  if (scheme) {
    const name = scheme[1].toLowerCase();
    if (name === "svn" || name === "http" || name === "https") return bad(t("这是仓库地址。{hint}", { hint: hostHint() }), text);
    if (name !== "ssh") return bad(t("这是 {name}:// 地址。{hint}", { name, hint: hostHint() }));
    text = text.slice(scheme[0].length).replace(/\/$/, "");
  }
  if (text.includes("/")) return bad(t("地址里带了路径。{hint}", { hint: hostHint() }));
  if (/\s/.test(text)) return bad(t("主机名里不能有空格。{hint}", { hint: hostHint() }));
  const out: HostInput = { host: text };
  const at = text.lastIndexOf("@");
  if (at >= 0) {
    out.user = text.slice(0, at);
    text = text.slice(at + 1);
  }
  // `[v6]:port`, or `name:port`; an address with several colons is an IPv6 address as it is.
  const bracket = text.match(/^\[([^\]]*)\](?::(.*))?$/);
  const single = bracket ? null : text.match(/^([^:]*):([^:]*)$/);
  const found = bracket ?? single;
  if (found) {
    if (found[2] !== undefined) {
      if (!/^\d+$/.test(found[2]) || +found[2] < 1 || +found[2] > 65535) return bad(t("冒号后面要是端口号（1 到 65535）"));
      out.port = found[2];
    }
    out.host = found[1];
  } else out.host = text;
  if (!out.host) return bad(hostHint());
  return out;
}
