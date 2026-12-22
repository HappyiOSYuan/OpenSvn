// Reading a name list from a file, and writing the new passwords out.
import type { UserImportResult } from "../api/types";
import { t } from "../i18n/core.ts";

export interface DecodedList {
  text: string;
  encoding: "UTF-8" | "GBK" | "UTF-16";
  /** The text reads like it was decoded with the wrong encoding. */
  garbled: boolean;
}

function decode(bytes: Uint8Array, encoding: string): string | null {
  try {
    return new TextDecoder(encoding, { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** Throws an Error with a message for the user when the file is not a text list. */
export function decodeList(bytes: Uint8Array): DecodedList {
  const [a, b] = bytes;
  if ((a === 0x50 && b === 0x4b) || (a === 0xd0 && b === 0xcf)) throw new Error(t("这是 Excel 工作簿，不是文本文件。请在 Excel 里另存为 CSV 再选，或直接把单元格复制粘贴进来。"));
  let encoding: DecodedList["encoding"] = "UTF-8";
  let text: string | null;
  if ((a === 0xff && b === 0xfe) || (a === 0xfe && b === 0xff)) {
    encoding = "UTF-16";
    text = decode(bytes, a === 0xff ? "utf-16le" : "utf-16be");
  } else {
    text = decode(bytes, "utf-8");
    if (text === null) {
      encoding = "GBK";
      text = decode(bytes, "gbk");
    }
  }
  if (text === null || text.includes("\u0000")) throw new Error(t("读不出这个文件的文字（不是 UTF-8 或 GBK 编码的文本文件）。请另存为 CSV UTF-8 再选。"));
  text = text.replace(/^\ufeff/, "");
  // Replacement and private-use characters, or the usual traces of an earlier wrong conversion.
  // i18n-ignore: traces of a wrong text conversion
  const garbled = /[\ufffd\ue000-\uf8ff]|锟斤拷|Ã[\u0080-\u00bf]|ï»¿/.test(text);
  return { text, encoding, garbled };
}

/** A spreadsheet takes such a cell for a formula. */
export const looksLikeFormula = (v: string) => /^[=+\-@\t\r]/.test(v);

export interface PasswordRow {
  name: string;
  password: string;
  generated: boolean;
  groups: string[];
  note: string;
}

// i18n-ignore: the header of the exported CSV does not follow the language
const HEAD = ["用户名", "密码", "密码来源", "组", "备注"];

/**
 * CSV with a BOM (Excel then reads Chinese). Cells that would run as a formula get a leading `'`,
 * but a password is never altered: when one starts that way the list is written as a tab-separated
 * `.txt` instead, which no spreadsheet opens by itself.
 */
export function passwordFile(rows: PasswordRow[], stamp: string): { name: string; text: string } {
  const asText = rows.some((r) => looksLikeFormula(r.password));
  const safe = (v: string) => (looksLikeFormula(v) ? `'${v}` : v);
  // i18n-ignore: content of the exported file
  const table = [HEAD, ...rows.map((r) => [safe(r.name), r.password, r.generated ? "自动生成" : "名单自带", safe(r.groups.join(" ")), safe(r.note)])];
  const quote = (v: string) => (/[",\r\n]|^\s|\s$/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);
  const lines = table.map((cells) => (asText ? cells.join("\t") : cells.map(quote).join(",")));
  return { name: t("新账号密码-{stamp}.{ext}", { stamp, ext: asText ? "txt" : "csv" }), text: `\ufeff${lines.join("\r\n")}\r\n` };
}

export const createdRows = (result: UserImportResult, noteOf: (line: number) => string): PasswordRow[] =>
  result.created.map((c) => ({ name: c.name, password: c.password, generated: c.generated, groups: c.groups, note: noteOf(c.line) }));
