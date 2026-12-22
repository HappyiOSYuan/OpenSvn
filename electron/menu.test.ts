import { test } from "node:test";
import assert from "node:assert/strict";
import type { MenuItemConstructorOptions } from "electron";
import { setLang } from "../src/i18n/core.ts";
import { menuTemplate } from "./menu.ts";

const all = (items: MenuItemConstructorOptions[]): MenuItemConstructorOptions[] => items.flatMap((i) => [i, ...(Array.isArray(i.submenu) ? all(i.submenu) : [])]);
const labels = (dev = false) => all(menuTemplate("OpenSvn", dev)).flatMap((i) => (i.label ? [i.label] : []));
const roles = (dev: boolean) => all(menuTemplate("OpenSvn", dev)).flatMap((i) => (i.role ? [i.role] : []));

test("the menu follows the language", () => {
  setLang("zh");
  assert.deepEqual(menuTemplate("OpenSvn", false).map((m) => m.label), ["OpenSvn", "文件", "编辑", "显示", "窗口", "帮助"]);
  setLang("en");
  assert.deepEqual(menuTemplate("OpenSvn", false).map((m) => m.label), ["OpenSvn", "File", "Edit", "View", "Window", "Help"]);
  for (const label of labels(true)) assert.doesNotMatch(label, /[\u4e00-\u9fff]/);
  setLang("zh");
});

test("system roles keep the shortcuts; reload and developer tools are for development only", () => {
  for (const role of ["quit", "close", "undo", "redo", "cut", "copy", "paste", "selectAll", "minimize", "togglefullscreen", "zoomIn", "zoomOut", "resetZoom"]) assert.ok(roles(false).includes(role as never), role);
  for (const role of ["reload", "forceReload", "toggleDevTools"]) {
    assert.ok(!roles(false).includes(role as never), role);
    assert.ok(roles(true).includes(role as never), role);
  }
  assert.ok(all(menuTemplate("OpenSvn", true)).every((i) => !i.accelerator));
});
