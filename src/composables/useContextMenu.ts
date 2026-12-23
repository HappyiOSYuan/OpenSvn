import { reactive } from "vue";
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

/** One shared context menu for the whole app (rendered by ContextMenu.vue). */
export const contextMenu = reactive({
  open: false,
  x: 0,
  y: 0,
  items: [] as ContextMenuItem[],
});

export function openContextMenu(e: MouseEvent, items: ContextMenuItem[]) {
  if (!items.length) return;
  e.preventDefault();
  e.stopPropagation();
  contextMenu.items = items;
  contextMenu.x = e.clientX;
  contextMenu.y = e.clientY;
  contextMenu.open = true;
}

export function closeContextMenu() {
  contextMenu.open = false;
}

/** Open the menu under a button (right edge aligned), for a "…" or "更多" button. */
export function openContextMenuAt(el: HTMLElement, items: ContextMenuItem[]) {
  if (!items.length) return;
  const r = el.getBoundingClientRect();
  contextMenu.items = items;
  contextMenu.x = Math.max(8, r.right - 248);
  contextMenu.y = r.bottom + 6;
  contextMenu.open = true;
}
