import { t } from "../../i18n";
import type { DiffFile, DiffLine, Hunk } from "../../api/types";

export interface Cell {
  no: number | null;
  text: string;
  kind: "ctx" | "del" | "add";
  mark: boolean;
  /** The text on the other side of a changed pair: the word-level highlight compares against it. */
  pair?: string;
  /** The line ended with CR LF. */
  cr?: boolean;
}
export type SideRow =
  | { t: "hunk"; text: string; first: boolean; label: string; ctx: string }
  | { t: "line"; l: Cell | null; r: Cell | null };
export type InlineRow =
  | { t: "hunk"; text: string; first: boolean; label: string; ctx: string }
  | { t: "line"; line: DiffLine; mark: boolean; pair?: string };

export const H_LINE = 20;
/** Hunk header bar (sticky at the top while its lines scroll). */
export const H_HUNK = 26;
/** Hunks longer than this get no word-level highlight (handoff 8). */
export const WORD_MAX = 200;
/** The explanation strip under a located line (26px bar plus 2px margins). */
export const H_NOTE = 30;

/** A line to scroll to and mark, with the note shown right under it. */
export interface DiffLocate {
  /** Line number in the new file. */
  line: number;
  kind: "secret" | "debug";
  text: string;
}
export type NoteRow = { t: "note"; kind: "secret" | "debug"; text: string };

/** Merge-conflict marker lines written into the working file by svn. */
export function isConflictMark(text: string): boolean {
  return /^(<{7}( |$)|={7}$|>{7}( |$))/.test(text);
}

function hunkText(header: string): string {
  return header.replace(/^@@ -/, "@@ −").replace(/ \+(\d)/, " +$1");
}

/** "@@ -40,16 +40,18 @@ calculateFee" -> label "第 40–57 行", function context "calculateFee". */
function hunkParts(h: Hunk): { label: string; ctx: string } {
  const m = h.header.match(/^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@\s*(.*)$/);
  const start = m ? Number(m[1]) : h.new_start;
  const len = m ? (m[2] === undefined ? 1 : Number(m[2])) : h.new_len;
  const end = Math.max(start, start + len - 1);
  return { label: start === end ? t("第 {start} 行", { start }) : t("第 {start}–{end} 行", { start, end }), ctx: m?.[3]?.trim() ?? "" };
}

function cell(line: DiffLine, side: "l" | "r", pair?: string): Cell {
  return {
    no: side === "l" ? line.old_no : line.new_no,
    text: line.text,
    kind: line.kind,
    mark: line.kind !== "del" && isConflictMark(line.text),
    pair,
    cr: line.cr,
  };
}

/** Visual rows a line takes when it wraps at `cols` columns (tabs count as 4). */
export function wrapLines(text: string, cols: number): number {
  if (cols <= 0 || text.length === 0) return 1;
  let len = text.length;
  if (text.includes("\t")) len += (text.split("\t").length - 1) * 3;
  return Math.max(1, Math.ceil(len / cols));
}

/** Side by side: runs of removed lines pair up with the added lines that follow them. */
export function sideRows(file: DiffFile): SideRow[] {
  const rows: SideRow[] = [];
  file.hunks.forEach((h, hi) => {
    rows.push({ t: "hunk", text: hunkText(h.header), first: hi === 0, ...hunkParts(h) });
    const words = h.lines.length <= WORD_MAX;
    let dels: DiffLine[] = [];
    let adds: DiffLine[] = [];
    const flush = () => {
      const n = Math.max(dels.length, adds.length);
      for (let i = 0; i < n; i++) {
        const d = dels[i];
        const a = adds[i];
        rows.push({
          t: "line",
          l: d ? cell(d, "l", words && a ? a.text : undefined) : null,
          r: a ? cell(a, "r", words && d ? d.text : undefined) : null,
        });
      }
      dels = [];
      adds = [];
    };
    for (const ln of h.lines) {
      if (ln.kind === "del") {
        if (adds.length) flush();
        dels.push(ln);
      } else if (ln.kind === "add") adds.push(ln);
      else {
        flush();
        rows.push({ t: "line", l: cell(ln, "l"), r: cell(ln, "r") });
      }
    }
    flush();
  });
  return rows;
}

export function inlineRows(file: DiffFile): InlineRow[] {
  const rows: InlineRow[] = [];
  file.hunks.forEach((h, hi) => {
    rows.push({ t: "hunk", text: hunkText(h.header), first: hi === 0, ...hunkParts(h) });
    const words = h.lines.length <= WORD_MAX;
    const lines = h.lines;
    // A run of removed lines followed by added lines pairs up by position (same as the side-by-side view).
    const pairOf = new Map<number, string>();
    if (words) {
      let i = 0;
      while (i < lines.length) {
        if (lines[i].kind !== "del") {
          i++;
          continue;
        }
        const d0 = i;
        while (i < lines.length && lines[i].kind === "del") i++;
        const a0 = i;
        while (i < lines.length && lines[i].kind === "add") i++;
        const nd = a0 - d0;
        const na = i - a0;
        for (let k = 0; k < Math.min(nd, na); k++) {
          pairOf.set(d0 + k, lines[a0 + k].text);
          pairOf.set(a0 + k, lines[d0 + k].text);
        }
      }
    }
    lines.forEach((line, li) => rows.push({ t: "line", line, mark: line.kind !== "del" && isConflictMark(line.text), pair: pairOf.get(li) }));
  });
  return rows;
}

/** Row ranges of the "places" (runs of changed lines with no unchanged line between): [first row, last row] in file order. */
export function placeRanges(rows: ({ t: string } & Record<string, unknown>)[]): [number, number][] {
  const out: [number, number][] = [];
  let first = -1;
  const close = (end: number) => {
    if (first >= 0) out.push([first, end]);
    first = -1;
  };
  rows.forEach((r, i) => {
    let changed = false;
    if (r.t === "line") {
      if ("line" in r) changed = (r.line as DiffLine).kind !== "ctx";
      else changed = ((r.l as Cell | null)?.kind ?? "ctx") !== "ctx" || ((r.r as Cell | null)?.kind ?? "ctx") !== "ctx";
    }
    if (changed) {
      if (first < 0) first = i;
    } else close(i - 1);
  });
  close(rows.length - 1);
  return out;
}

/** Lines of a plain diff that are only a line-end change: how many, which way, and how many lines really changed. */
export function eolSummary(file: DiffFile): { pairs: number; real: number; from: "CRLF" | "LF" | null } {
  let pairs = 0;
  let crDel = 0;
  let crAdd = 0;
  for (const h of file.hunks) {
    let dels: DiffLine[] = [];
    let adds: DiffLine[] = [];
    const flush = () => {
      const used = new Set<number>();
      for (const d of dels) {
        const k = adds.findIndex((a, i) => !used.has(i) && a.text === d.text && !!a.cr !== !!d.cr);
        if (k < 0) continue;
        used.add(k);
        pairs++;
        if (d.cr) crDel++;
        else crAdd++;
      }
      dels = [];
      adds = [];
    };
    for (const l of h.lines) {
      if (l.kind === "del") {
        if (adds.length) flush();
        dels.push(l);
      } else if (l.kind === "add") adds.push(l);
      else flush();
    }
    flush();
  }
  return { pairs, real: Math.max(file.added, file.removed) - pairs, from: crDel === crAdd ? null : crDel > crAdd ? "CRLF" : "LF" };
}
