// The English tables, one file per area, merged here. A new area is added to AREAS.
import access from "./access.ts";
import common from "./common.ts";
import commit from "./commit.ts";
import conflict from "./conflict.ts";
import history from "./history.ts";
import native from "./native.ts";
import notify from "./notify.ts";
import repo from "./repo.ts";
import server from "./server.ts";
import serverHooks from "./server-hooks.ts";
import settings from "./settings.ts";
import shell from "./shell.ts";
import updater from "./updater.ts";
import workspace from "./workspace.ts";
import { mergeTables } from "./merge.ts";

export const AREAS: Record<string, Record<string, string>> = { common, shell, settings, updater, notify, native, workspace, commit, history, conflict, repo, server, access, "server-hooks": serverHooks };

export const en: Record<string, string> = mergeTables(AREAS);
