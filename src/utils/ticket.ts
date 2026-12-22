/** The ticket format as the regular expression the commit rules script uses (core `ticket_pattern`). */
export function ticketPattern(format: string, regex: boolean): string {
  if (regex) return format;
  return format
    .split(/(\{n\}|\{KEY\})/)
    .map((p) => (p === "{n}" ? "[0-9]+" : p === "{KEY}" ? "[A-Z][A-Z0-9]*" : p.replace(/[.[\]()*+?{}|^$\\]/g, "\\$&")))
    .join("");
}

const POSIX: Record<string, string> = { digit: "0-9", alpha: "A-Za-z", alnum: "A-Za-z0-9", upper: "A-Z", lower: "a-z", space: "\\s" };

/** Try a commit message against the format: passes, is refused, or the expression is broken. */
export function testTicket(format: string, regex: boolean, message: string): "ok" | "no" | "bad" {
  if (!format.trim()) return "bad";
  try {
    const source = ticketPattern(format, regex).replace(/\[:(\w+):\]/g, (all, name: string) => POSIX[name] ?? all);
    return new RegExp(source, "m").test(message) ? "ok" : "no";
  } catch {
    return "bad";
  }
}
