/** One table out of the areas. The same key twice is fine only with the same translation. */
export function mergeTables(areas: Record<string, Record<string, string>>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [area, table] of Object.entries(areas)) {
    for (const [key, text] of Object.entries(table)) {
      if (Object.prototype.hasOwnProperty.call(out, key) && out[key] !== text) throw new Error(`i18n: "${key}" has two translations (${area}: "${text}" / "${out[key]}")`);
      out[key] = text;
    }
  }
  return out;
}
