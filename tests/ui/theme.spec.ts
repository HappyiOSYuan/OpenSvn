import { test, expect } from "./fixtures";
import type { Page } from "@playwright/test";

// Every hue a working copy, repository bookmark or server node can get (settings.ts HUE_RING + 176 / 330);
// 0.28 is the chroma factor of a tag working copy.
const HUES = [258, 196, 300, 222, 330, 176, 280, 240];
const SCS = [1, 0.28];

/** [foreground token, background layers bottom-up, minimum ratio] */
type Pair = [string, string[], number];

const pagePairs: Pair[] = [
  ...["--paper", "--paper-2", "--glass-1", "--glass-3s"].flatMap((bg): Pair[] => [
    ["--ink", [bg], 4.5],
    ["--ink-2", [bg], 4.5],
    ["--ink-3", [bg], 4.5],
  ]),
  ["--on-pri-c", ["--paper", "--sel"], 4.5],
  ["--on-pri", ["--pri"], 4.5],
  ["--on-pri", ["--pri-hi"], 4.5],
  ["--pri-ink", ["--paper"], 4.5],
  ["--icon-subtle", ["--paper"], 3],
  ["--icon-selected", ["--paper", "--sel"], 3],
  ["--border-bold", ["--paper"], 3],
  ["--border-focused", ["--paper"], 3],
  ["--border-focused", ["--glass-1"], 3],
  ["--text-danger", ["--paper", "--c-conf-bg"], 4.5],
  ["--text-warning", ["--paper", "--c-mod-bg"], 4.5],
  ["--text-success", ["--paper", "--c-add-bg"], 4.5],
];

/** The pod floats over the page, including over added and removed diff lines. */
const podPairs: Pair[] = ["--d-add", "--d-del", "--paper"].flatMap((under): Pair[] => {
  const pod = ["--paper", under, "--pod"];
  return [
    ["--pod-ink", pod, 4.5],
    ["--pod-ink-2", pod, 4.5],
    ["--pod-pri", pod, 4.5],
    ["--pod-ok", pod, 3],
    ["--pod-warn", pod, 3],
    ["--pod-err", pod, 3],
  ];
});
podPairs.push(
  ["--on-pod-pri", ["--pod-pri"], 4.5],
  ["--on-pod-pri", ["--pod-pri-hovered"], 4.5],
  ["--on-pod-pri", ["--pod-warn"], 4.5],
  ["--on-pod-pri", ["--pod-err"], 4.5],
  ["--pod-ink", ["--paper", "--pod", "--pod-btn"], 4.5],
  ["--pod-ink-2", ["--paper", "--pod-panel-bg"], 4.5],
);

/** Returns every pair below its threshold, for all hues. Colors are resolved by the browser and composited on a canvas. */
const failures = (page: Page, dark: boolean, pairs: Pair[]) =>
  page.evaluate(
    ({ dark, pairs, HUES, SCS }) => {
      const root = document.documentElement;
      // html.rm gives every element a 120ms transition: the probe would be read half way between two colors.
      root.classList.remove("rm");
      const style = document.createElement("style");
      style.textContent = "html:root:root *, :root { transition: none !important; }";
      document.head.append(style);
      root.classList.toggle("dark", dark);
      const probe = document.body.appendChild(document.createElement("i"));
      const g = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
      const paint = (layers: string[]) => {
        g.clearRect(0, 0, 1, 1);
        for (const name of layers) {
          probe.style.color = `var(${name})`;
          g.fillStyle = getComputedStyle(probe).color;
          g.fillRect(0, 0, 1, 1);
        }
        return [...g.getImageData(0, 0, 1, 1).data].slice(0, 3);
      };
      const lum = (c: number[]) => {
        const [r, gr, b] = c.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
        return 0.2126 * r + 0.7152 * gr + 0.0722 * b;
      };
      const out: string[] = [];
      for (const h of HUES)
        for (const sc of SCS) {
          root.style.setProperty("--h", String(h));
          root.style.setProperty("--sc", String(sc));
          for (const [fg, bg, min] of pairs) {
            const a = lum(paint(bg));
            const b = lum(paint([...bg, fg]));
            const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
            if (ratio < min) out.push(`${fg} on ${bg.join(" + ")} h=${h} sc=${sc}: ${ratio.toFixed(2)} < ${min}`);
          }
        }
      probe.remove();
      return out;
    },
    { dark, pairs, HUES, SCS },
  );

test("UI-140 深色：所有仓库色下页面与状态舱的对比度达标", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  expect(await failures(page, true, [...pagePairs, ...podPairs])).toEqual([]);
});

test("UI-141 浅色：状态舱在所有仓库色下对比度达标，描边看得见", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  const border: Pair[] = [
    ["--pod-border", ["--paper", "--pod"], 3],
    ["--pod-border", ["--paper"], 3],
    ["--pod-border", ["--paper", "--d-add"], 3],
    ["--pod-border", ["--paper", "--d-del"], 3],
    ["--pod-btn-border", ["--paper", "--pod"], 3],
  ];
  expect(await failures(page, false, [...podPairs, ...border])).toEqual([]);
});

test("UI-142 状态舱浅色是浅底深字，深色是深底浅字", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  const read = () =>
    page.locator(".pod").evaluate((pod) => {
      const g = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
      const value = (color: string) => {
        g.clearRect(0, 0, 1, 1);
        g.fillStyle = color;
        g.fillRect(0, 0, 1, 1);
        const [r, gr, b] = g.getImageData(0, 0, 1, 1).data;
        return (r + gr + b) / 3;
      };
      const s = getComputedStyle(pod);
      return { bg: value(s.backgroundColor), ink: value(s.color) };
    });
  await page.evaluate(() => document.documentElement.classList.remove("dark"));
  await expect.poll(async () => (await read()).bg).toBeGreaterThan(200);
  expect((await read()).ink).toBeLessThan(80);
  await page.evaluate(() => document.documentElement.classList.add("dark"));
  await expect.poll(async () => (await read()).bg).toBeLessThan(80);
  expect((await read()).ink).toBeGreaterThan(160);
});

/** Contrast between two colors of one element and what is painted behind it, composited on a canvas. */
const measure = (page: Page, selector: string, what: "border" | "knob") =>
  page.locator(selector).evaluateAll((els, what) => {
    const g = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
    const paint = (layers: string[]) => {
      g.clearRect(0, 0, 1, 1);
      for (const c of layers) {
        g.fillStyle = c;
        g.fillRect(0, 0, 1, 1);
      }
      const [r, gr, b] = [...g.getImageData(0, 0, 1, 1).data].map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
      return 0.2126 * r + 0.7152 * gr + 0.0722 * b;
    };
    const ratio = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const backdrop = (el: Element) => {
      const out: string[] = [];
      for (let n: Element | null = el; n; n = n.parentElement) out.unshift(getComputedStyle(n).backgroundColor);
      return out;
    };
    // The color of the 1px inset ring: the computed box-shadow lists "color 0px 0px 0px 1px inset".
    const ring = (el: Element) => getComputedStyle(el).boxShadow.match(/((?:rgba?|oklch|oklab|color)\([^()]*\)) 0px 0px 0px 1px inset/)?.[1];
    return els
      .filter((el) => (el as HTMLElement).offsetWidth > 0)
      .map((el) => {
        const name = (el.closest("[role=group], [role=tablist]") ?? el).textContent!.trim().replace(/\s+/g, " ");
        const edge = ring(el);
        const behind = backdrop(el.parentElement!);
        const fill = getComputedStyle(el).backgroundColor;
        return {
          name,
          edge: edge ? ratio(paint([...behind, edge]), paint(behind)) : 0,
          fill: what === "knob" ? ratio(paint([...behind, fill]), paint(behind)) : 0,
        };
      });
  }, what);

test("UI-143 深色：分段控件的选中格和次要按钮的描边看得出来", async ({ openScenario }) => {
  const page = await openScenario("settings", { theme: "dark" });
  await page.evaluate(() => document.documentElement.classList.remove("rm"));
  await page.addStyleTag({ content: "html:root:root *, :root { transition: none !important; }" });
  await page.evaluate(() => document.documentElement.classList.add("dark"));
  const knobs = await measure(page, ".seg .knob, .mode-sw .knob", "knob");
  expect(knobs.length).toBeGreaterThan(1);
  for (const k of knobs) {
    expect(k.edge, `${k.name} 选中格描边`).toBeGreaterThanOrEqual(3);
    expect(k.fill, `${k.name} 选中格底色`).toBeGreaterThanOrEqual(1.4);
  }
  const buttons = await measure(page, "button.btn.out:not(:disabled)", "border");
  expect(buttons.length).toBeGreaterThan(0);
  for (const b of buttons) expect(b.edge, `按钮「${b.name}」描边`).toBeGreaterThanOrEqual(3);
});

for (const [width, height] of [[1280, 800], [960, 600]]) {
  test(`UI-144 改名提示条的按钮完整显示（${width}×${height}）`, async ({ openScenario }) => {
    const page = await openScenario("live");
    await page.setViewportSize({ width, height });
    const button = page.locator(".pairban button");
    await expect(button).toBeVisible();
    const cut = await button.evaluate((b) => {
      const btn = b.getBoundingClientRect();
      const bar = b.parentElement!.getBoundingClientRect();
      return { overflow: btn.right - bar.right, clipped: b.scrollWidth - b.clientWidth };
    });
    expect(cut.overflow).toBeLessThanOrEqual(0);
    expect(cut.clipped).toBeLessThanOrEqual(0);
  });
}
