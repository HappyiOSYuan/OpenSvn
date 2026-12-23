// Dialogs stack in the order they open: the latest one is on top and is the only one that answers Esc / Tab.
import { ref, type Ref } from "vue";

/** Dialogs stay between these, under the menus and popovers (60 and up) that they open themselves. */
const BASE = 40;
const MAX = 58;

interface Lowered {
  el: HTMLElement;
  zIndex: string;
}
interface Entry {
  z: number;
  card: () => HTMLElement | null;
  /** Popovers that were already open when this dialog opened: kept under it until it closes. */
  lowered: Lowered[];
  /** Another dialog is on top of this one (it steps back, ".dlg-under"). Kept as it was after `close`. */
  under: Ref<boolean>;
}

const stack: Entry[] = [];

function lowerPopovers(z: number): Lowered[] {
  const out: Lowered[] = [];
  const floating = [...document.body.children, ...document.querySelectorAll(".ql-root")] as HTMLElement[];
  for (const el of floating) {
    if (el.id === "app" || el.classList.contains("dlg-root")) continue;
    const s = getComputedStyle(el);
    if ((s.position !== "fixed" && s.position !== "absolute") || !(Number(s.zIndex) >= z)) continue;
    out.push({ el, zIndex: el.style.zIndex });
    el.style.zIndex = String(z - 1);
  }
  return out;
}

const restack = () => stack.forEach((e, i) => (e.under.value = i < stack.length - 1));

export const dialogOpen = () => stack.length > 0;

/** After the top dialog closed: make sure the focus is in the one now on top. */
export function focusTopDialog() {
  const card = stack[stack.length - 1]?.card();
  if (card && !card.contains(document.activeElement)) card.focus();
}

/** One per dialog shell. `z` keeps its value after `close`, so the leave animation does not change layers. */
export function useDialogLayer(card: () => HTMLElement | null) {
  const z = ref(BASE);
  const under = ref(false);
  let entry: Entry | null = null;
  const isTop = () => entry !== null && stack[stack.length - 1] === entry;
  return {
    z,
    under,
    isTop,
    open() {
      if (entry) return;
      z.value = stack.length ? Math.min(MAX, Math.max(...stack.map((e) => e.z)) + 1) : BASE;
      entry = { z: z.value, card, lowered: lowerPopovers(z.value), under };
      stack.push(entry);
      restack();
    },
    /** Returns whether it was the top one. */
    close(): boolean {
      if (!entry) return false;
      const wasTop = isTop();
      const i = stack.indexOf(entry);
      stack.splice(i, 1);
      if (stack[i]) stack[i].lowered.push(...entry.lowered);
      else for (const l of entry.lowered) l.el.style.zIndex = l.zIndex;
      entry = null;
      restack();
      return wasTop;
    },
  };
}
