import { openDialog as open } from "./api/bridge";
import type { Router } from "vue-router";
import { toCommandError } from "./api/svn";
import { useToastStore } from "./stores/toast";
import { useWorkspaceStore } from "./stores/workspace";
import { t } from "./i18n";

/** Pick a folder and register it as a working copy; returns true when one was added. */
export async function openWorkspaceDialog(router: Router): Promise<boolean> {
  const toast = useToastStore();
  const picked = await open({ directory: true, multiple: false, title: t("选择工作副本目录") });
  if (typeof picked !== "string") return false;
  try {
    await useWorkspaceStore().add(picked);
  } catch (e) {
    const err = toCommandError(e);
    toast.error(err.kind === "not_working_copy" ? () => t("该目录不是有效的工作副本") : err.message);
    return false;
  }
  await router.push("/workspace");
  return true;
}
