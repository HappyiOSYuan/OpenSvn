import { reactive } from "vue";
import type { Component } from "vue";

export interface ContextMenuItem {
  label: string;
  icon?: Component;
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
