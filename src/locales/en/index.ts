// The English tables, one file per area, merged here. A new area is added to AREAS.
import access from "./access.ts";
import common from "./common.ts";
import commit from "./commit.ts";
import conflict from "./conflict.ts";
import history from "./history.ts";
import native from "./native.ts";
import notify from "./notify.ts";
import repo from "./repo.ts";
import panelsBranch from "./panels-branch.ts";
import panelsConflict from "./panels-conflict.ts";
import panelsCommit from "./panels-commit.ts";
import panelsDiff from "./panels-diff.ts";
import panelsRepo from "./panels-repo.ts";
import panelsHistory from "./panels-history.ts";
import server from "./server.ts";
import serverHooks from "./server-hooks.ts";
import settings from "./settings.ts";
import shell from "./shell.ts";
import storesChanges from "./stores-changes.ts";
import storesFiles from "./stores-files.ts";
import storesRepo from "./stores-repo.ts";
import storesServer from "./stores-server.ts";
import storesMenu from "./stores-menu.ts";
import updater from "./updater.ts";
import workspace from "./workspace.ts";
import { mergeTables } from "./merge.ts";

export const AREAS: Record<string, Record<string, string>> = { common, shell, settings, updater, notify, native, workspace, commit, history, conflict, repo, server, storesChanges, storesFiles, storesRepo, storesServer, storesMenu, panelsBranch, panelsConflict, panelsCommit, panelsDiff, panelsRepo, panelsHistory, access, "server-hooks": serverHooks };

export const en: Record<string, string> = mergeTables(AREAS);
