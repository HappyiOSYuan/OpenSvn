// A small, safe Markdown reader for release notes: headings, lists, tables, paragraphs, code, bold, italics, links.
// It produces data (no HTML strings), so raw HTML in the notes is shown as plain text and never interpreted; images keep only their alt text.

export type Inline = { t: "text" | "code" | "b" | "i"; text: string } | { t: "a"; text: string; href: string };

export type Block =
  | { t: "h"; level: number; inline: Inline[] }
  | { t: "ul"; items: Inline[][] }
  | { t: "ol"; items: Inline[][] }
  | { t: "p"; inline: Inline[] }
  | { t: "pre"; text: string }
  | { t: "table"; head: Inline[][]; rows: Inline[][][]; cls: ("" | "mono" | "num")[] };

const SIZE_RE = /^[\d.,]+\s*(B|KB|MB|GB|KiB|MiB|GiB)$/i;

export function inline(src: string): Inline[] {
  const out: Inline[] = [];
  let rest = src.replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1");
  const re = /`([^`]+)`|\*\*([^*]+)\*\*|__([^_]+)__|\[([^\]]+)\]\(([^)\s]+)[^)]*\)|(?<![\w*])\*([^*\s][^*]*)\*(?!\w)|(?<![\w_])_([^_\s][^_]*)_(?!\w)/;
  while (rest) {
    const m = re.exec(rest);
    if (!m) {
      out.push({ t: "text", text: rest });
      break;
    }
    if (m.index > 0) out.push({ t: "text", text: rest.slice(0, m.index) });
    if (m[1] !== undefined) out.push({ t: "code", text: m[1] });
    else if (m[2] !== undefined || m[3] !== undefined) out.push({ t: "b", text: m[2] ?? m[3] });
    else if (m[4] !== undefined) {
      if (/^https?:\/\//i.test(m[5])) out.push({ t: "a", text: m[4], href: m[5] });
      else out.push({ t: "text", text: m[4] });
    } else out.push({ t: "i", text: m[6] ?? m[7] });
    rest = rest.slice(m.index + m[0].length);
  }
  return out;
}

const cells = (line: string): string[] =>
  line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split("|")
    .map((c) => c.trim());

const isSep = (line: string) => /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(line);

const plain = (parts: Inline[]) => parts.map((p) => p.text).join("");

export function parseMd(src: string): Block[] {
  const lines = src.replace(/\r\n?/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }
    const fence = /^\s*```/.exec(line);
    if (fence) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !/^\s*```/.test(lines[i])) body.push(lines[i++]);
      i++;
      blocks.push({ t: "pre", text: body.join("\n") });
      continue;
    }
    const h = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (h) {
      blocks.push({ t: "h", level: h[1].length, inline: inline(h[2]) });
      i++;
      continue;
    }
    if (line.includes("|") && i + 1 < lines.length && isSep(lines[i + 1])) {
      const head = cells(line).map(inline);
      i += 2;
      const rows: Inline[][][] = [];
      while (i < lines.length && lines[i].includes("|") && lines[i].trim()) rows.push(cells(lines[i++]).map(inline));
      const cls = head.map((_, c): "" | "mono" | "num" => {
        const col = rows.map((r) => r[c] ?? []);
        if (col.length && col.every((cell) => SIZE_RE.test(plain(cell).trim()))) return "num";
        if (col.length && col.every((cell) => cell.length === 1 && cell[0].t === "code")) return "mono";
        return "";
      });
      blocks.push({ t: "table", head, rows, cls });
      continue;
    }
    const li = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(line);
    if (li) {
      const ordered = /\d/.test(li[1]);
      const items: Inline[][] = [];
      while (i < lines.length) {
        const m = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(lines[i]);
        if (!m || /\d/.test(m[1]) !== ordered) break;
        let text = m[2];
        i++;
        while (i < lines.length && lines[i].trim() && /^\s{2,}\S/.test(lines[i]) && !/^\s*([-*+]|\d+[.)])\s+/.test(lines[i])) text += " " + lines[i++].trim();
        items.push(inline(text));
      }
      blocks.push(ordered ? { t: "ol", items } : { t: "ul", items });
      continue;
    }
    const para: string[] = [];
    while (i < lines.length && lines[i].trim() && !/^(#{1,6}\s|\s*```|\s*([-*+]|\d+[.)])\s+)/.test(lines[i]) && !(lines[i].includes("|") && i + 1 < lines.length && isSep(lines[i + 1]))) para.push(lines[i++].trim());
    blocks.push({ t: "p", inline: inline(para.join(" ")) });
  }
  return blocks;
}
