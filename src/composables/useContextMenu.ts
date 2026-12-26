import { computed, reactive, shallowRef } from "vue";
import type { Component } from "vue";

export interface ContextMenuItem {
  label: string;
  icon?: Component;
  /** A second, quieter line under the label. */
  sub?: string;
  disabled?: boolean;
  /** Removes or destroys something: drawn in red. */
  danger?: boolean;
  /** A divider before this item. */
  sepBefore?: boolean;
  /** A check mark at the right edge: the choice in force. */
  checked?: boolean;
  /** A small heading row instead of an item (not clickable). */
  head?: boolean;
  run: () => void;
}

/** The items, or a function that makes them: a function is worked out again when the language changes, so an open menu follows it. */
export type ContextMenuSource = ContextMenuItem[] | (() => ContextMenuItem[]);

const source = shallowRef<ContextMenuSource>([]);
const current = computed<ContextMenuItem[]>(() => (typeof source.value === "function" ? source.value() : source.value));
const makeItems = (src: ContextMenuSource): ContextMenuItem[] => (typeof src === "function" ? src() : src);

/** One shared context menu for the whole app (rendered by ContextMenu.vue). */
export const contextMenu = reactive({
  open: false,
  x: 0,
  y: 0,
  get items(): ContextMenuItem[] {
    return current.value;
  },
});

export function openContextMenu(e: MouseEvent, items: ContextMenuSource) {
  if (!makeItems(items).length) return;
  e.preventDefault();
  e.stopPropagation();
  source.value = items;
  contextMenu.x = e.clientX;
  contextMenu.y = e.clientY;
  contextMenu.open = true;
}

export function closeContextMenu() {
  contextMenu.open = false;
}

/** Open the menu under a button (right edge aligned), for a "…" or "更多" button. */
export function openContextMenuAt(el: HTMLElement, items: ContextMenuSource) {
  if (!makeItems(items).length) return;
  const r = el.getBoundingClientRect();
  source.value = items;
  contextMenu.x = Math.max(8, r.right - 248);
  contextMenu.y = r.bottom + 6;
  contextMenu.open = true;
}
