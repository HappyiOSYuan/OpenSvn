import { onBeforeUnmount, ref } from "vue";
import { useClStore } from "../../stores/changelist";

/** 落点：`g:分组名`、`un`（未分组）、`new`（新建分组）。 */
export interface DragState {
  ids: string[];
  over: string | null;
  x: number;
  y: number;
  /** 已松手，小卡在飞向落点 / 弹回，不再跟手。 */
  dropping: boolean;
  /** 已经在拖动一阵了：入场动画只放一次。 */
  moved: boolean;
}

const EASE_OUT = "cubic-bezier(.05,.7,.1,1)";
const reduced = () => document.documentElement.classList.contains("rm");
const THRESHOLD = 5;
const EDGE = 32;
const MAX_SPEED = 12;

/**
 * 拖动文件行到分组（handoff 4）：按住行移动超过 5px 开始；小卡跟手；落点用 `data-drop` 找；
 * 松手飞进分组标题的数字，不能放 / 没落在落点 / 按 Esc 弹回原行；列表上下边缘 32px 内自动滚动。
 */
export function useClDrag(o: {
  enabled: () => boolean;
  scroller: () => HTMLElement | null;
  /** 从哪一行开始拖：这行在多选里就拖所有选中的，否则只拖这一行。 */
  idsFor: (path: string) => string[];
  onStart: () => void;
  onDrop: (target: string, ids: string[]) => void;
}) {
  const cl = useClStore();
  const drag = ref<DragState | null>(null);
  let start: { x: number; y: number; path: string } | null = null;
  let raf = 0;
  let anim: Animation | null = null;
  let lastY = 0;
  let lastX = 0;
  let moves = 0;

  function resolve(zone: string | null, ids: string[]): string | null {
    if (!zone) return null;
    if (zone === "un") return ids.some((id) => cl.groupOf(id)) ? "un" : null;
    if (zone.startsWith("g:")) {
      const name = zone.slice(2);
      return ids.every((id) => cl.groupOf(id) === name) ? null : zone;
    }
    return zone;
  }
  function hit(x: number, y: number): string | null {
    const el = document.elementFromPoint(x, y);
    return el?.closest<HTMLElement>("[data-drop]")?.dataset.drop ?? null;
  }

  function onDown(e: PointerEvent, path: string) {
    if (e.button !== 0 || !o.enabled() || (e.target as HTMLElement).closest(".cb")) return;
    start = { x: e.clientX, y: e.clientY, path };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
  }
  function onMove(e: PointerEvent) {
    if (!start) return;
    lastX = e.clientX;
    lastY = e.clientY;
    if (!drag.value || drag.value.dropping) {
      if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < THRESHOLD) return;
      anim?.cancel();
      anim = null;
      o.onStart();
      moves = 0;
      drag.value = { ids: o.idsFor(start.path), over: null, x: e.clientX, y: e.clientY, dropping: false, moved: false };
      window.addEventListener("keydown", onKey, true);
      raf = requestAnimationFrame(tick);
    }
    const d = drag.value;
    d.x = e.clientX;
    d.y = e.clientY;
    d.over = resolve(hit(e.clientX, e.clientY), d.ids);
    // 入场动画（160ms）只放一次：之后跟手的每一帧都不再动画
    if (++moves >= 12) d.moved = true;
  }
  /** 上下边缘 32px 内自动滚动：速度随距离线性 0–12px/帧。 */
  function tick() {
    const d = drag.value;
    const el = o.scroller();
    if (!d || d.dropping) return;
    if (el) {
      const r = el.getBoundingClientRect();
      if (lastX >= r.left && lastX <= r.right) {
        if (lastY < r.top + EDGE) el.scrollTop -= Math.min(MAX_SPEED, ((r.top + EDGE - lastY) / EDGE) * MAX_SPEED);
        else if (lastY > r.bottom - EDGE) el.scrollTop += Math.min(MAX_SPEED, ((lastY - (r.bottom - EDGE)) / EDGE) * MAX_SPEED);
        d.over = resolve(hit(lastX, lastY), d.ids);
      }
    }
    raf = requestAnimationFrame(tick);
  }
  function cleanup() {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("keydown", onKey, true);
    cancelAnimationFrame(raf);
    start = null;
  }
  /** 拖过之后浏览器还会在松手处补一个 click：吞掉，免得选中变了。 */
  function swallowClick() {
    const stop = (ev: Event) => {
      ev.stopPropagation();
      ev.preventDefault();
    };
    window.addEventListener("click", stop, true);
    window.setTimeout(() => window.removeEventListener("click", stop, true), 0);
  }

  function onUp() {
    const d = drag.value;
    cleanup();
    if (!d || d.dropping) return;
    swallowClick();
    const ok = d.ids.filter((id) => !cl.whyNot(id));
    if (!d.over || !ok.length) return void springBack(d);
    if (d.over === "new") {
      drag.value = null;
      o.onDrop("new", d.ids);
      return;
    }
    void fly(d);
  }
  function onCancel() {
    const d = drag.value;
    cleanup();
    if (d && !d.dropping) void springBack(d);
  }
  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || !drag.value || drag.value.dropping) return;
    e.stopPropagation();
    e.preventDefault();
    const d = drag.value;
    cleanup();
    void springBack(d);
  }

  const ghost = () => document.querySelector<HTMLElement>(".drag-ghost");
  const done = () => {
    drag.value = null;
    anim = null;
  };

  /** 放下：小卡飞向标题上的数字，缩小淡出（220ms ease-out）。 */
  async function fly(d: DragState) {
    d.dropping = true;
    const g = ghost();
    const target = document.querySelector<HTMLElement>(d.over === "un" ? ".cl-un-h .ct" : `[data-ct="${CSS.escape(d.over!.slice(2))}"]`);
    if (g && target) {
      const gr = g.getBoundingClientRect();
      const tr = target.getBoundingClientRect();
      anim = g.animate(
        reduced()
          ? [{ opacity: 1 }, { opacity: 0 }]
          : [{ transform: "rotate(-1.5deg)", opacity: 1 }, { transform: `translate(${tr.left - gr.left - 10}px, ${tr.top - gr.top - 8}px) scale(.6) rotate(0deg)`, opacity: 0 }],
        { duration: reduced() ? 120 : 220, easing: reduced() ? "linear" : EASE_OUT, fill: "forwards" },
      );
      await anim.finished.catch(() => undefined);
    }
    const over = d.over!;
    done();
    o.onDrop(over, d.ids);
  }
  /** 弹回：小卡回原行，rotate→0、opacity→0.4（260ms 弹簧）。 */
  async function springBack(d: DragState) {
    d.dropping = true;
    const g = ghost();
    const src = document.querySelector<HTMLElement>(`.ws-row[data-path="${CSS.escape(d.ids[0])}"]`);
    if (g) {
      const spring = getComputedStyle(document.documentElement).getPropertyValue("--spring").trim() || EASE_OUT;
      if (src && !reduced()) {
        const gr = g.getBoundingClientRect();
        const r = src.getBoundingClientRect();
        anim = g.animate([{ transform: "rotate(-1.5deg)" }, { transform: `translate(${r.left - gr.left + 6}px, ${r.top - gr.top}px) rotate(0deg)`, opacity: 0.4 }], { duration: 260, easing: spring, fill: "forwards" });
      } else anim = g.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 120, easing: "linear", fill: "forwards" });
      await anim.finished.catch(() => undefined);
    }
    done();
  }

  onBeforeUnmount(() => {
    cleanup();
    anim?.cancel();
  });

  return { drag, onDown };
}
