// Electron main process: window, native dialogs, and the `opensvn-core` backend process.
import { app, BrowserWindow, dialog, ipcMain, Menu, nativeTheme, shell, type BrowserWindowConstructorOptions, type MessageBoxOptions, type OpenDialogOptions, type SaveDialogOptions } from "electron";
import { mkdirSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { CloseIntent } from "./closeIntent";
import { quitCancel, quitText, quitTitle, quitWait, type QuitTask } from "../src/utils/quitTasks";
import { getLang, t } from "../src/i18n/core.ts";
import { initLang } from "./lang";
import { menuTemplate } from "./menu";
import { Core, type CoreReply } from "./core";
import { decideOpen } from "./openPath";
import { lockCopy, sweepCopies } from "./openTemp";
import { Notifier } from "./notify";
import { initUpdater, updaterCancelInstall, updaterRelabel, updaterWillQuit } from "./updater";

const DEV_URL = "http://localhost:1420";
const isDev = !app.isPackaged;
const smokeDir = process.env.OPENSVN_SMOKE;

/** Backend commands that change files or servers; while one runs the app must not restart for an update. */
const WRITE_METHODS = new Set([
  "svn_update", "svn_commit", "svn_checkout", "svn_revert", "svn_add", "svn_cleanup", "svn_delete_unversioned",
  "svn_resolve", "svn_resolve_blocks", "svn_resolve_prop", "svn_resolve_tree", "svn_resolve_working",
  "snapshot_restore", "snapshot_undo_update", "stash_save", "stash_apply", "svn_delete", "svn_file_op_undo", "svn_fix_rename",
  "svn_prop_set", "svn_prop_delete", "svn_revert_hunk", "svn_patch_apply", "svn_patch_undo", "svn_patch_clean_rejects",
  "repo_admin_create", "repo_admin_delete", "backup_create", "backup_restore", "authz_save", "authz_rollback", "authz_apply_edits",
  "hook_install", "hook_uninstall",
  "hook_file_save", "hook_file_restore", "hook_file_delete", "hook_enable", "hook_disable",
  "hook_rules_save", "hook_rules_remove", "hook_message_save", "hook_message_remove",
  "hook_form_save", "hook_form_remove", "hook_notify_test",
  "user_disable", "user_enable", "note_set", "repo_verify", "backup_verify",
  "server_schedule_save", "server_schedule_remove", "server_schedule_run", "repo_dump", "repo_load",
  "users_import_apply", "authz_copy_apply", "hook_use_defaults", "workspace_trash",
]);
let writesRunning = 0;
let notifier: Notifier;
/** Exports, imports and test runs in flight: quitting cancels them, so the user is asked first. */
const longTasks = new Set<QuitTask>();
const LONG_METHODS: Record<string, QuitTask["op"]> = { repo_dump: "dump", repo_load: "load", server_schedule_run: "testrun" };
/** The backend gives cancelled work 20 s to clean up (core/src/server/mod.rs); wait a little longer. */
const CLEANUP_STOP_MS = 25_000;

/** The 60 backend commands the page may call (the only methods `core:invoke` forwards). */
const METHODS = new Set([
  "svn_detect",
  "svn_set_custom_path",
  "svn_install_brew",
  "svn_status",
  "svn_status_cached",
  "svn_status_fast",
  "wc_watch",
  "wc_unwatch",
  "svn_info",
  "svn_diff",
  "svn_diff_stats",
  "svn_precommit_check",
  "svn_revert",
  "svn_add",
  "svn_cleanup",
  "svn_delete_unversioned",
  "svn_conflict_detail",
  "svn_resolve_blocks",
  "svn_resolve",
  "svn_resolve_prop",
  "svn_resolve_tree",
  "svn_update",
  "svn_incoming_count",
  "svn_commit",
  "svn_message_history",
  "svn_log",
  "svn_incoming_log",
  "svn_revision_files",
  "svn_blame",
  "svn_checkout",
  "svn_cancel",
  "svn_trust_cert",
  "svn_auth_list",
  "svn_auth_remove",
  "snapshot_list",
  "snapshot_detail",
  "snapshot_preview",
  "snapshot_restore",
  "snapshot_undo_update",
  "snapshot_delete",
  "snapshot_clear_all",
  "snapshot_usage",
  "stash_save",
  "stash_list",
  "stash_detail",
  "stash_preview",
  "stash_apply",
  "stash_delete",
  "changelist_list",
  "changelist_create",
  "changelist_add",
  "changelist_remove",
  "changelist_rename",
  "changelist_delete",
  "repo_layout",
  "repo_branches",
  "repo_list",
  "repo_rev_exists",
  "branch_create",
  "svn_switch",
  "switch_undo",
  "merge_eligible",
  "merge_precheck",
  "merge_preview",
  "svn_merge",
  "merge_undo",
  "svn_revert_commits_precheck",
  "svn_revert_commits_preview",
  "svn_revert_commits",
  "svn_restore_options",
  "svn_restore_to_revision",
  "svn_restore_undo",
  "svn_compare",
  "svn_compare_file",
  "svn_relocate_check",
  "svn_relocate",
  "wc_list_dir",
  "wc_item_detail",
  "svn_lock",
  "svn_unlock",
  "svn_lock_info",
  "svn_ignore",
  "svn_unignore",
  "svn_ignore_preview",
  "svn_move",
  "svn_move_many",
  "svn_delete",
  "svn_file_op_undo",
  "svn_rename_candidates",
  "svn_fix_rename",
  "svn_prop_set",
  "svn_prop_delete",
  "svn_revert_hunk",
  "svn_patch_create",
  "svn_patch_preview",
  "svn_patch_apply",
  "svn_patch_undo",
  "svn_patch_clean_rejects",
  "ext_tools_detect",
  "ext_tool_validate",
  "ext_tool_diff",
  "ext_tool_merge",
  "ext_tool_try",
  "svn_resolve_working",
  "settings_get",
  "settings_set",
  "app_info",
  "workspace_list",
  "workspace_add",
  "workspace_remove",
  "workspace_trash",
  "server_nodes",
  "server_node_set",
  "server_node_add",
  "server_node_probe",
  "server_node_trust",
  "server_node_remove",
  "server_tools",
  "server_status",
  "server_start",
  "server_stop",
  "server_autostart",
  "server_firewall",
  "repo_admin_list",
  "repo_admin_info",
  "repo_admin_tree",
  "repo_admin_path_kinds",
  "repo_admin_create",
  "repo_admin_delete",
  "repo_admin_url",
  "users_list",
  "users_add",
  "users_reset_password",
  "users_remove",
  "users_group_add",
  "users_group_remove",
  "users_group_set_members",
  "users_import_preview",
  "users_import_apply",
  "authz_copy_preview",
  "authz_copy_apply",
  "authz_get",
  "authz_parse",
  "authz_preview",
  "authz_save",
  "authz_backups",
  "authz_backup_text",
  "authz_rollback",
  "authz_effective",
  "authz_apply_edits",
  "authz_move_to_repo",
  "authz_protect_preview",
  "hook_status",
  "hook_preview",
  "hook_install",
  "hook_selftest",
  "hook_uninstall",
  "hook_fix_permissions",
  "hook_files",
  "hook_file_read",
  "hook_file_check",
  "hook_file_preview",
  "hook_file_save",
  "hook_file_backups",
  "hook_file_restore",
  "hook_file_delete",
  "hook_default_script",
  "hook_use_defaults",
  "server_hook_locate",
  "hook_enable",
  "hook_disable",
  "hook_rules_get",
  "hook_rules_preview",
  "hook_rules_save",
  "hook_rules_remove",
  "hook_message_get",
  "hook_message_preview",
  "hook_message_save",
  "hook_message_remove",
  "hook_forms_get",
  "hook_form_save",
  "hook_form_remove",
  "hook_try",
  "hook_notify_test",
  "hook_log_read",
  "backup_list",
  "backup_create",
  "backup_delete",
  "backup_restore",
  "user_disable",
  "user_enable",
  "user_access",
  "notes_get",
  "note_set",
  "repo_verify",
  "backup_verify",
  "verify_cancel",
  "verify_status",
  "server_schedule_get",
  "server_schedule_preview",
  "server_schedule_save",
  "server_schedule_remove",
  "server_schedule_run",
  "server_schedule_cancel",
  "server_schedule_log",
  "repo_dump",
  "repo_load",
  "repo_load_check",
  "dump_status",
  "dump_cancel",
  "repo_bookmarks_list",
  "repo_bookmark_add",
  "repo_bookmark_rename",
  "repo_bookmark_set_url",
  "repo_bookmark_remove",
  "repo_bookmark_hide",
  "repo_bookmark_unhide",
  "repo_info",
  "repo_cat",
  "repo_props",
  "repo_log",
  "repo_blame",
  "repo_mkdir",
  "repo_move",
  "repo_delete",
  "repo_copy",
  "repo_restore_deleted",
  "repo_lock",
  "repo_unlock",
  "svn_set_depth",
  "svn_import_preview",
  "svn_import",
  "svn_export",
  "svn_copy_in_wc",
  "wc_format_check",
  "svn_upgrade",
  "client_cert_list",
  "client_cert_set",
  "client_cert_remove",
  "client_cert_inspect",
  "client_cert_unlock",
  "client_cert_reminders",
  "ssh_test",
  "ssh_trust_host",
  "ssh_info",
  "history_cache_status",
  "history_cache_list",
  "history_cache_build",
  "history_cache_update",
  "history_cache_rebuild",
  "history_cache_clear",
  "history_search",
  "bugtraq_rules",
  "bugtraq_manual_set",
  "bugtraq_manual_remove",
  "bugtraq_match",
  "bugtraq_validate",
  "update_preflight",
  "update_preflight_diff",
  "svn_update_with_choices",
  "kept_local_list",
  "image_versions",
  "timeline",
  "cmdlog_list",
  "cmdlog_get",
  "cmdlog_note",
  "cmdlog_export",
  "cmdlog_clear",
  "cmdlog_stats",
  "terminal_list",
  "open_terminal",
  "quick_look",
  "quick_look_export",
  "preview_file",
]);

const EVENTS = new Set(["svn-progress", "svn-transfer", "svn-install-log", "svn-install-finished", "wc-status-delta", "server-backup", "history-cache-progress", "history-search-batch", "verify-progress", "schedule-progress", "dump-progress"]);

app.setName("OpenSvn");

let core: Core;
const closeIntent = new CloseIntent();
let mainWindow: BrowserWindow | null = null;

function coreBinary(): string {
  if (process.env.OPENSVN_CORE) return process.env.OPENSVN_CORE;
  const exe = process.platform === "win32" ? "opensvn-core.exe" : "opensvn-core";
  return isDev ? path.join(app.getAppPath(), "core", "target", "debug", exe) : path.join(process.resourcesPath, exe);
}

/** Windows 11 starts at build 22000; Mica needs it. */
function windowsHasMica(): boolean {
  if (process.platform !== "win32") return false;
  const build = Number(os.release().split(".")[2]);
  return Number.isFinite(build) && build >= 22000;
}

/** Opaque window colour before the page paints (Windows without Mica). Keep equal to the .os-splash background (--surface-canvas) in index.html. */
const SPLASH_BG = { light: "#DFE9F7", dark: "#0f1017" };

function windowOptions(): BrowserWindowConstructorOptions {
  const options: BrowserWindowConstructorOptions = {
    title: "OpenSvn",
    width: 1280,
    height: 800,
    minWidth: 960,
    minHeight: 600,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  };
  if (process.platform === "darwin") {
    Object.assign(options, {
      titleBarStyle: "hidden",
      // Inside the sidebar panel (left 8, top 8, drag strip 40): 14px from its edge, centered on the strip.
      trafficLightPosition: { x: 22, y: 22 },
      vibrancy: "sidebar",
      visualEffectState: "followWindow",
      backgroundColor: "#00000000",
    });
  } else if (windowsHasMica()) {
    Object.assign(options, { backgroundMaterial: "mica", backgroundColor: "#00000000" });
  } else {
    options.backgroundColor = nativeTheme.shouldUseDarkColors ? SPLASH_BG.dark : SPLASH_BG.light;
  }
  return options;
}

function createWindow(): BrowserWindow {
  const win = new BrowserWindow(windowOptions());
  win.once("ready-to-show", () => win.show());
  if (process.platform === "darwin") {
    // Below 1100px the sidebar is a 60px rail: pull the three buttons in so they stay inside it.
    let railButtons = false;
    // The user collapsed the sidebar: same rail, whatever the width.
    let collapsed = false;
    const placeButtons = () => {
      const rail = collapsed || win.getContentSize()[0] < 1100;
      if (rail === railButtons) return;
      railButtons = rail;
      win.setWindowButtonPosition({ x: rail ? 12 : 22, y: 22 });
    };
    win.on("resize", placeButtons);
    win.webContents.ipc.on("window:sidebar-rail", (_event, rail: unknown) => {
      collapsed = rail === true;
      placeButtons();
    });
    win.once("ready-to-show", placeButtons);
  }

  // The page refuses to close while something is unsaved; it asks the user and says what they chose.
  win.on("close", () => closeIntent.windowClosing());
  win.webContents.ipc.on("window:close-tasks", (event) => {
    const tasks = closeIntent.exits(process.platform) ? [...longTasks] : [];
    if (tasks.length) win.show();
    event.returnValue = tasks;
  });
  win.webContents.ipc.on("window:close-answer", (_event, proceed: unknown) => {
    const step = closeIntent.answer(proceed === true);
    if (step === "quit") app.quit();
    else if (step === "close") win.close();
    else if (step === "reload") win.webContents.reload();
    else updaterCancelInstall();
  });

  // No new windows and no navigation away from the app; http(s) links open in the browser.
  win.webContents.setWindowOpenHandler(({ url }) => {
    openExternal(url);
    return { action: "deny" };
  });
  win.webContents.on("will-navigate", (event, url) => {
    const here = win.webContents.getURL();
    if (url.split("?")[0] === here.split("?")[0] && (isDev || url.startsWith("file:"))) return;
    event.preventDefault();
    openExternal(url);
  });

  if (isDev) void win.loadURL(process.env.OPENSVN_URL ?? DEV_URL);
  else void win.loadFile(path.join(app.getAppPath(), "dist", "index.html"), process.env.OPENSVN_NO_SPLASH ? { query: { nosplash: "1" } } : undefined);
  win.on("closed", () => {
    closeIntent.windowClosed();
    if (mainWindow === win) mainWindow = null;
  });
  return win;
}

function openExternal(url: string): void {
  try {
    const { protocol } = new URL(url);
    if (protocol === "http:" || protocol === "https:") void shell.openExternal(url);
  } catch {
    /* not a URL: ignore */
  }
}

/** Where the temporary copies of repository and history files are exported to before they are opened. */
const openDir = (): string => path.join(app.getPath("temp"), "opensvn-open");

function registerIpc(): void {
  ipcMain.handle("core:invoke", (_event, method: unknown, params: unknown): Promise<CoreReply> | CoreReply => {
    if (typeof method !== "string" || !METHODS.has(method)) {
      return { err: { kind: "other", code: null, message: `unknown method ${String(method)}` } };
    }
    const safeParams = params && typeof params === "object" ? params : {};
    const writes = WRITE_METHODS.has(method);
    const run = () => notifier.track(method, safeParams, writes, () => core.invoke(method, safeParams));
    if (!writes) return run();
    writesRunning += 1;
    const op = LONG_METHODS[method];
    const task: QuitTask | null = op ? { op, repo: String((safeParams as { repo?: unknown }).repo ?? "") } : null;
    if (task) longTasks.add(task);
    return run().finally(() => {
      writesRunning -= 1;
      if (task) longTasks.delete(task);
    });
  });

  ipcMain.handle("app:version", (): string => app.getVersion());

  ipcMain.handle("shell:reveal", (_event, target: unknown): void => {
    if (typeof target === "string" && path.isAbsolute(target)) shell.showItemInFolder(target);
  });

  // A few well-known folders (default places of a checkout or an export) and the folder "open with the default app" files go to.
  ipcMain.handle("app:path", (_event, name: unknown): string => {
    if (name === "home" || name === "desktop" || name === "documents" || name === "downloads") return app.getPath(name);
    if (name === "open") return openDir();
    return "";
  });

  // Hands a file to the system (the default application): "" = opened, null = the user cancelled, otherwise why not. What is allowed is decided here, not by the page: see openPath.ts.
  ipcMain.handle("shell:open-path", async (event, target: unknown): Promise<string | null> => {
    const decision = decideOpen(target, { home: app.getPath("home"), platform: process.platform });
    if (decision.action === "reject") return decision.reason;
    lockCopy(decision.path, openDir());
    if (decision.action === "confirm") {
      const options: MessageBoxOptions = {
        type: "warning",
        message: t("要打开“{name}”吗？", { name: path.basename(decision.path) }),
        detail: `${t("这是可执行或脚本类文件，打开它就等于运行它。请确认你信任它的来源。")}\n\n${decision.path}`,
        buttons: [t("取消"), t("仍然打开")],
        defaultId: 0,
        cancelId: 0,
      };
      const parent = BrowserWindow.fromWebContents(event.sender);
      const { response } = parent ? await dialog.showMessageBox(parent, options) : await dialog.showMessageBox(options);
      if (response !== 1) return null;
    }
    const failed = await shell.openPath(decision.path);
    // The system's words alone do not say what went wrong.
    return failed && t("系统里可能没有能打开它的程序（{error}）", { error: failed });
  });

  // Writes the text to the one file the user picks in the save dialog; nothing else is ever written.
  ipcMain.handle("dialog:save-text", async (event, opts: unknown): Promise<string | null> => {
    const o = (opts && typeof opts === "object" ? opts : {}) as Record<string, unknown>;
    if (typeof o.text !== "string") return null;
    const dialogOptions: SaveDialogOptions = {};
    if (typeof o.title === "string") dialogOptions.title = o.title;
    if (typeof o.defaultName === "string") dialogOptions.defaultPath = path.join(app.getPath("downloads"), path.basename(o.defaultName));
    const parent = BrowserWindow.fromWebContents(event.sender);
    const result = parent ? await dialog.showSaveDialog(parent, dialogOptions) : await dialog.showSaveDialog(dialogOptions);
    if (result.canceled || !result.filePath) return null;
    writeFileSync(result.filePath, o.text, "utf8");
    return result.filePath;
  });

  // Only returns the picked path (the backend writes the file); the dialog asks before replacing.
  ipcMain.handle("dialog:save-path", async (event, opts: unknown): Promise<string | null> => {
    const o = (opts && typeof opts === "object" ? opts : {}) as Record<string, unknown>;
    const dialogOptions: SaveDialogOptions = {};
    if (typeof o.title === "string") dialogOptions.title = o.title;
    if (typeof o.defaultPath === "string") dialogOptions.defaultPath = o.defaultPath;
    const parent = BrowserWindow.fromWebContents(event.sender);
    const result = parent ? await dialog.showSaveDialog(parent, dialogOptions) : await dialog.showSaveDialog(dialogOptions);
    return result.canceled || !result.filePath ? null : result.filePath;
  });

  ipcMain.handle("dialog:open", async (event, opts: unknown): Promise<string | string[] | null> => {
    const o = (opts && typeof opts === "object" ? opts : {}) as Record<string, unknown>;
    const properties: NonNullable<OpenDialogOptions["properties"]> = [o.directory === true ? "openDirectory" : "openFile"];
    if (o.multiple === true) properties.push("multiSelections");
    if (o.directory === true) properties.push("createDirectory");
    const dialogOptions: OpenDialogOptions = { properties };
    if (typeof o.title === "string") dialogOptions.title = o.title;
    if (typeof o.defaultPath === "string") dialogOptions.defaultPath = o.defaultPath;
    if (Array.isArray(o.filters)) {
      dialogOptions.filters = o.filters
        .filter((f): f is { name: string; extensions: string[] } => !!f && typeof f.name === "string" && Array.isArray(f.extensions))
        .map((f) => ({ name: f.name, extensions: f.extensions.map(String) }));
    }
    const parent = BrowserWindow.fromWebContents(event.sender);
    const result = parent ? await dialog.showOpenDialog(parent, dialogOptions) : await dialog.showOpenDialog(dialogOptions);
    if (result.canceled || result.filePaths.length === 0) return null;
    return o.multiple === true ? result.filePaths : result.filePaths[0];
  });
}

/** OPENSVN_SMOKE=<dir>: screenshot + app_info / svn_detect, then quit. */
function runSmoke(win: BrowserWindow, dir: string): void {
  win.webContents.once("did-finish-load", () => {
    setTimeout(async () => {
      mkdirSync(dir, { recursive: true });
      const image = await win.webContents.capturePage();
      writeFileSync(path.join(dir, "smoke.png"), image.toPNG());
      const info = await core.invoke("app_info", {});
      const detect = await core.invoke("svn_detect", {});
      writeFileSync(path.join(dir, "smoke.json"), JSON.stringify({ app_info: info, svn_detect: detect }, null, 2));
      app.quit();
    }, 2000);
  });
}

app.on("before-quit", (event) => {
  closeIntent.quitRequested();
  // macOS with the window closed: there is no page to ask, so the system dialog does.
  if (process.platform !== "darwin" || !longTasks.size || BrowserWindow.getAllWindows().length) return;
  app.focus({ steal: true });
  const chosen = dialog.showMessageBoxSync({ type: "warning", message: quitTitle(), detail: quitText([...longTasks]), buttons: [quitWait(), quitCancel()], defaultId: 0, cancelId: 0 });
  if (chosen === 1) return;
  event.preventDefault();
  closeIntent.answer(false);
  updaterCancelInstall();
});

let quitting = false;
// `will-quit`, not `before-quit`: the window may refuse to close (unsaved hook script), and then
// the app must go on with its backend running.
app.on("will-quit", (event) => {
  if (quitting) return;
  event.preventDefault();
  quitting = true;
  const install = updaterWillQuit();
  // setImmediate: with no backend running `stop()` resolves at once, and Electron ignores an
  // `app.quit()` made while `will-quit` is still being handled; the app would then never exit.
  void core.stop(longTasks.size ? CLEANUP_STOP_MS : undefined).finally(() =>
    setImmediate(() => {
      install();
      app.quit();
    }),
  );
});

app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit();
});

app.on("activate", () => {
  if (BrowserWindow.getAllWindows().length === 0) mainWindow = createWindow();
});

void app.whenReady().then(() => {
  // Before the backend and the window: both start in the chosen language.
  const setMenu = () => {
    if (process.platform === "darwin") Menu.setApplicationMenu(Menu.buildFromTemplate(menuTemplate(app.name, isDev)));
  };
  initLang(() => {
    setMenu();
    void core.invoke("set_lang", { lang: getLang() });
    updaterRelabel();
  });
  setMenu();
  core = new Core(coreBinary(), app.getPath("userData"), (event, payload) => {
    if (!EVENTS.has(event)) return;
    for (const win of BrowserWindow.getAllWindows()) win.webContents.send(`core:event:${event}`, payload);
  });
  core.start();
  // The same id as the installer's shortcut, or Windows shows no notifications.
  if (process.platform === "win32") app.setAppUserModelId("com.opensvn.app");
  notifier = new Notifier({
    core,
    window: () => (mainWindow && !mainWindow.isDestroyed() ? mainWindow : null),
    show: () => {
      mainWindow ??= createWindow();
      if (mainWindow.isMinimized()) mainWindow.restore();
      mainWindow.show();
      app.focus({ steal: true });
      mainWindow.focus();
      return mainWindow;
    },
  });
  notifier.registerIpc();
  notifier.start();
  registerIpc();
  sweepCopies(openDir());
  // A restart for an update is refused during other writes; the long tasks get the quit question instead.
  initUpdater({ isBusy: () => writesRunning > 0, blocksRestart: () => writesRunning > longTasks.size });
  mainWindow = createWindow();
  if (smokeDir) runSmoke(mainWindow, smokeDir);
});
