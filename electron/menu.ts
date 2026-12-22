// The macOS menu bar in the chosen language. System roles only, so copy and paste, undo, close,
// minimize, full screen, zoom and quit behave as with Electron's default menu. Windows keeps its own.
import type { MenuItemConstructorOptions } from "electron";
import { t } from "../src/i18n/core.ts";

type Item = MenuItemConstructorOptions;
const line: Item = { type: "separator" };
const item = (role: NonNullable<Item["role"]>, label: string): Item => ({ role, label });

/** `dev` adds reload and the developer tools. Call again after the language changes. */
export function menuTemplate(appName: string, dev: boolean): Item[] {
  return [
    {
      label: appName,
      submenu: [
        item("about", t("关于 {app}", { app: appName })),
        line,
        item("services", t("服务", { ctx: "menu" })),
        line,
        item("hide", t("隐藏 {app}", { app: appName })),
        item("hideOthers", t("隐藏其他", { ctx: "menu" })),
        item("unhide", t("全部显示", { ctx: "menu" })),
        line,
        item("quit", t("退出 {app}", { app: appName })),
      ],
    },
    { label: t("文件", { ctx: "menu" }), submenu: [item("close", t("关闭窗口", { ctx: "menu" }))] },
    {
      label: t("编辑", { ctx: "menu" }),
      submenu: [
        item("undo", t("撤销", { ctx: "menu" })),
        item("redo", t("重做", { ctx: "menu" })),
        line,
        item("cut", t("剪切", { ctx: "menu" })),
        item("copy", t("复制", { ctx: "menu" })),
        item("paste", t("粘贴", { ctx: "menu" })),
        item("pasteAndMatchStyle", t("粘贴并匹配样式", { ctx: "menu" })),
        item("delete", t("删除", { ctx: "menu" })),
        item("selectAll", t("全选", { ctx: "menu" })),
        line,
        { label: t("语音", { ctx: "menu" }), submenu: [item("startSpeaking", t("开始朗读", { ctx: "menu" })), item("stopSpeaking", t("停止朗读", { ctx: "menu" }))] },
      ],
    },
    {
      label: t("显示", { ctx: "menu" }),
      submenu: [
        ...(dev ? [item("reload", t("重新载入", { ctx: "menu" })), item("forceReload", t("强制重新载入", { ctx: "menu" })), item("toggleDevTools", t("开发者工具", { ctx: "menu" })), line] : []),
        item("resetZoom", t("实际大小", { ctx: "menu" })),
        item("zoomIn", t("放大", { ctx: "menu" })),
        item("zoomOut", t("缩小", { ctx: "menu" })),
        line,
        item("togglefullscreen", t("切换全屏幕", { ctx: "menu" })),
      ],
    },
    { role: "window", label: t("窗口", { ctx: "menu" }), submenu: [item("minimize", t("最小化", { ctx: "menu" })), item("zoom", t("缩放", { ctx: "menu" })), line, item("front", t("前置全部窗口", { ctx: "menu" }))] },
    // Empty on purpose: macOS puts its menu search field here.
    { role: "help", label: t("帮助", { ctx: "menu" }), submenu: [] },
  ];
}
