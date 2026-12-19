/** 贮藏：文件行缩成小条飞进顶栏「贮藏」按钮，取回时从按钮飞回（handoff 6）。 */
export interface FlyChip {
  x: number;
  y: number;
  cls: string;
  ch: string;
  name: string;
}

const EASE = "cubic-bezier(.05,.7,.1,1)";
const reduced = () => document.documentElement.classList.contains("rm");

/** 读出当前列表里这些文件行的位置、徽标和名字（最多 6 行）。 */
export function captureRows(paths: string[]): FlyChip[] {
  const want = new Set(paths);
  const out: FlyChip[] = [];
  document.querySelectorAll<HTMLElement>(".ws-row[data-path]").forEach((row) => {
    const p = row.dataset.path ?? "";
    if (!want.has(p) || out.length >= 6) return;
    const r = row.getBoundingClientRect();
    const b = row.querySelector<HTMLElement>(".badge");
    out.push({
      x: r.left + 6,
      y: r.top + 3,
      cls: Array.from(b?.classList ?? []).find((c) => /^[CMAUXD]$/.test(c)) ?? "M",
      ch: b?.textContent?.trim() ?? "M",
      name: row.querySelector(".nm")?.textContent?.trim() ?? p.split("/").pop() ?? p,
    });
  });
  return out;
}

/** back = false：行位置 → 按钮；back = true：按钮 → 行位置。 */
export async function flyChips(chips: FlyChip[], btn: HTMLElement | null, back = false): Promise<void> {
  if (!btn || reduced() || !chips.length) return;
  const b = btn.getBoundingClientRect();
  const bx = b.left + 10;
  const by = b.top + 2;
  const jobs = chips.slice(0, 6).map((c, i) => {
    const el = document.createElement("div");
    el.className = "fly-chip";
    el.setAttribute("aria-hidden", "true");
    const badge = document.createElement("span");
    badge.className = `badge ${c.cls}`;
    badge.textContent = c.ch;
    el.append(badge, document.createTextNode(c.name));
    el.style.left = `${c.x}px`;
    el.style.top = `${c.y}px`;
    document.body.appendChild(el);
    const dx = bx - c.x;
    const dy = by - c.y;
    const frames: Keyframe[] = back
      ? [
          { transform: `translate(${dx}px, ${dy}px) scale(.5)`, opacity: 0 },
          { transform: `translate(${dx * 0.45}px, ${dy * 0.45 - 30}px) scale(.8)`, opacity: 1, offset: 0.45 },
          { transform: "none", opacity: 1 },
        ]
      : [
          { transform: "none", opacity: 1 },
          { transform: `translate(${dx * 0.55}px, ${dy * 0.55 - 30}px) scale(.8)`, opacity: 1, offset: 0.55 },
          { transform: `translate(${dx}px, ${dy}px) scale(.5)`, opacity: 0 },
        ];
    return el
      .animate(frames, { duration: 300, delay: i * 30, easing: EASE, fill: "both" })
      .finished.catch(() => undefined)
      .then(() => el.remove());
  });
  await Promise.all(jobs);
  if (!back) catchBump(btn);
}

/** 入口接住：按钮 1→1.06→1（弹簧 260ms），数字弹一下。 */
export function catchBump(btn: HTMLElement) {
  if (reduced()) return;
  btn.classList.remove("catch");
  void btn.offsetWidth;
  btn.classList.add("catch");
  const n = btn.querySelector<HTMLElement>(".bn");
  if (n) {
    n.classList.remove("bump");
    void n.offsetWidth;
    n.classList.add("bump");
  }
}
