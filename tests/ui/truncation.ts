import { expect } from "./fixtures";
import type { Page } from "@playwright/test";

/**
 * No button, tab or label under `root` is cut off: none has more content than room (unless it is
 * meant to end with an ellipsis), no button wraps its text, and none sticks out of the window.
 */
export async function expectNoTruncation(page: Page, root = "body") {
  // Measured until it holds: right after a resize the layout may still be settling.
  const measure = () => page.evaluate((selector) => {
    const found: string[] = [];
    const scope = document.querySelector(selector);
    if (!scope) return [`missing ${selector}`];
    const controls = "button, [role=tab], label, .tag, .st-tag, .st-l, .st-h";
    for (const el of scope.querySelectorAll<HTMLElement>(`${controls}, button span`)) {
      const box = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      if (!box.width || !box.height || style.visibility === "hidden" || !el.textContent?.trim()) continue;
      const name = `${el.tagName.toLowerCase()}.${el.className} "${el.textContent.trim().slice(0, 60)}"`;
      // An ellipsis on the element or on the part that holds the text is a design choice.
      const ellipsis = style.textOverflow === "ellipsis" || [...el.querySelectorAll("*")].some((c) => getComputedStyle(c).textOverflow === "ellipsis");
      if (!ellipsis && el.clientWidth && el.scrollWidth > el.clientWidth + 1) found.push(`cut off: ${name} ${el.scrollWidth} > ${el.clientWidth}`);
      if (box.right > window.innerWidth + 1 || box.left < -1) found.push(`outside the window: ${name}`);
      if (el.matches(".btn, .seg button")) {
        const range = document.createRange();
        const tops: number[] = [];
        const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
        for (let n = walker.nextNode(); n; n = walker.nextNode()) {
          if (!n.textContent?.trim()) continue;
          range.selectNodeContents(n);
          for (const r of range.getClientRects()) tops.push(r.top);
        }
        if (tops.length && Math.max(...tops) - Math.min(...tops) > 8) found.push(`wraps: ${name}`);
      }
    }
    return found;
  }, root);
  await expect.poll(measure, { message: "文字被截断或撑破布局", timeout: 3000 }).toEqual([]);
  if ((await page.evaluate(() => document.documentElement.lang)) !== "en") return;
  // Fonts are wider on other systems (Windows, the CI Macs): English has to fit with room to spare.
  const wide = await page.addStyleTag({ content: "html[lang=en] * { letter-spacing: .03em !important }" });
  await expect.poll(measure, { message: "英文加宽后（模拟较宽的字体）文字被截断或撑破布局", timeout: 3000 }).toEqual([]);
  await wide.evaluate((el) => (el as Element).remove());
}
