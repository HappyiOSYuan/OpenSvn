import type { Router } from "vue-router";
import { applyPlatform } from "./platform";
import { useAccessStore } from "./stores/access";
import { useSettingsStore } from "./stores/settings";
import { useSvnStore } from "./stores/svn";
import { useWorkspaceStore } from "./stores/workspace";

const VIEW_ROUTES = ["workspace", "commit", "history", "conflict"];

/** After svn is available: load the workspace list and land on welcome or the workspace view. */
export async function proceed(router: Router): Promise<void> {
  const svn = useSvnStore();
  const ws = useWorkspaceStore();
  if (svn.detection?.kind !== "found") {
    await router.replace("/setup");
    return;
  }
  try {
    await ws.load();
  } catch {
    /* an unreadable list behaves like an empty one */
  }
  const access = useAccessStore();
  void access.loadCerts().then(() => access.checkReminders());
  const name = String(router.currentRoute.value.name ?? "");
  if (ws.list.length === 0) {
    if (name !== "settings") await router.replace("/welcome");
  } else if (!VIEW_ROUTES.includes(name) && name !== "settings") {
    await router.replace("/workspace");
  }
}

/** App start: theme, svn detection, then routing. The wizard shows its "checking" card meanwhile. */
export async function boot(router: Router): Promise<void> {
  void applyPlatform();
  await useSettingsStore().load();
  const svn = useSvnStore();
  await router.isReady();
  if (router.currentRoute.value.name !== "settings") await router.replace("/setup");
  await svn.detect();
  await proceed(router);
}
