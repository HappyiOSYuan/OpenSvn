// The English tables, one file per area, merged here. A new area is added to AREAS.
import common from "./common.ts";
import commit from "./commit.ts";
import conflict from "./conflict.ts";
import history from "./history.ts";
import native from "./native.ts";
import notify from "./notify.ts";
import repo from "./repo.ts";
import server from "./server.ts";
import settings from "./settings.ts";
import shell from "./shell.ts";
import updater from "./updater.ts";
import workspace from "./workspace.ts";
import files from "./files.ts";
import rev from "./rev.ts";
import viewsCmdlog from "./views-cmdlog.ts";
import viewsCommit from "./views-commit.ts";
import viewsConflict from "./views-conflict.ts";
import viewsHistory from "./views-history.ts";
import viewsRepo from "./views-repo.ts";
import viewsServer from "./views-server.ts";
import viewsSetup from "./views-setup.ts";
import viewsWorkspace from "./views-workspace.ts";
import { mergeTables } from "./merge.ts";

export const AREAS: Record<string, Record<string, string>> = { common, shell, settings, updater, notify, native, workspace, commit, history, conflict, repo, server, files, rev, "views-cmdlog": viewsCmdlog, "views-commit": viewsCommit, "views-conflict": viewsConflict, "views-history": viewsHistory, "views-repo": viewsRepo, "views-server": viewsServer, "views-setup": viewsSetup, "views-workspace": viewsWorkspace };

export const en: Record<string, string> = mergeTables(AREAS);
