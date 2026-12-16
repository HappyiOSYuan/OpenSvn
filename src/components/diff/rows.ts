import type { DiffFile, DiffLine } from "../../api/types";

export interface Cell {
  no: number | null;
  text: string;
  kind: "ctx" | "del" | "add";
  mark: boolean;
}
export type SideRow =
  | { t: "hunk"; text: string; first: boolean }
  | { t: "line"; l: Cell | null; r: Cell | null };
export type InlineRow =
  | { t: "hunk"; text: string; first: boolean }
  | { t: "line"; line: DiffLine; mark: boolean };

export const H_LINE = 20;
export const H_HUNK = 24;

/** Merge-conflict marker lines written into the working file by svn. */
export function isConflictMark(text: string): boolean {
  return /^(<{7}( |$)|={7}$|>{7}( |$))/.test(text);
}

function hunkText(header: string): string {
  return header.replace(/^@@ -/, "@@ −").replace(/ \+(\d)/, " +$1");
}

function cell(line: DiffLine, side: "l" | "r"): Cell {
  return {
    no: side === "l" ? line.old_no : line.new_no,
    text: line.text,
    kind: line.kind,
    mark: line.kind !== "del" && isConflictMark(line.text),
  };
}

/** Side by side: runs of removed lines pair up with the added lines that follow them. */
export function sideRows(file: DiffFile): SideRow[] {
  const rows: SideRow[] = [];
  file.hunks.forEach((h, hi) => {
    rows.push({ t: "hunk", text: hunkText(h.header), first: hi === 0 });
    let dels: DiffLine[] = [];
    let adds: DiffLine[] = [];
    const flush = () => {
      const n = Math.max(dels.length, adds.length);
      for (let i = 0; i < n; i++) {
        rows.push({ t: "line", l: dels[i] ? cell(dels[i], "l") : null, r: adds[i] ? cell(adds[i], "r") : null });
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
    rows.push({ t: "hunk", text: hunkText(h.header), first: hi === 0 });
    for (const line of h.lines) rows.push({ t: "line", line, mark: line.kind !== "del" && isConflictMark(line.text) });
  });
  return rows;
}
