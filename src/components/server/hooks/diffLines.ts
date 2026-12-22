export interface DiffRow {
  t: "" | "add" | "del" | "hk";
  n: number | null;
  s: string;
}

/** A unified diff as rows; the line number is the new one, the old one for a removed line. */
export function diffRows(diff: string): DiffRow[] {
  const out: DiffRow[] = [];
  let a = 0;
  let b = 0;
  for (const line of diff.replace(/\n$/, "").split("\n")) {
    const hunk = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/);
    if (hunk) {
      a = Number(hunk[1]);
      b = Number(hunk[2]);
      out.push({ t: "hk", n: null, s: line });
    } else if (!out.length || line.startsWith("\\")) continue;
    else if (line.startsWith("+")) out.push({ t: "add", n: b++, s: line.slice(1) });
    else if (line.startsWith("-")) out.push({ t: "del", n: a++, s: line.slice(1) });
    else {
      a++;
      out.push({ t: "", n: b++, s: line.slice(1) });
    }
  }
  return out;
}
