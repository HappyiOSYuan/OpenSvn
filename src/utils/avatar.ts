/** The colour and letters of an account's avatar. */
export const avHue = (s: string) => {
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) % 360;
  return [20, 60, 140, 200, 250, 290, 330][h % 7];
};
export const avTxt = (s: string) =>
  s.replace(/[^a-z]/gi, " ").trim().split(/\s+/).map((x) => x[0]).join("").slice(0, 2).toUpperCase() || s.slice(0, 2).toUpperCase();
