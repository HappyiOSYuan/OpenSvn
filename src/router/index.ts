import { createRouter, createWebHashHistory } from "vue-router";
import SetupView from "../views/SetupView.vue";
import WelcomeView from "../views/WelcomeView.vue";
import WorkspaceView from "../views/WorkspaceView.vue";
import CommitView from "../views/CommitView.vue";
import CmdLogView from "../views/CmdLogView.vue";
import HistoryView from "../views/HistoryView.vue";
import ConflictView from "../views/ConflictView.vue";
import SettingsView from "../views/SettingsView.vue";
import ServerView from "../views/ServerView.vue";
import ServerRepoView from "../views/ServerRepoView.vue";
import ServerPeopleView from "../views/ServerPeopleView.vue";
import ServerVerifyView from "../views/ServerVerifyView.vue";
import RepoView from "../views/RepoView.vue";
import { useWorkspaceStore } from "../stores/workspace";
import { useServerStore } from "../stores/server";

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: "/", redirect: "/setup" },
    { path: "/setup", name: "setup", component: SetupView, meta: { bare: true } },
    { path: "/welcome", name: "welcome", component: WelcomeView, meta: { legacy: false } },
    { path: "/workspace", name: "workspace", component: WorkspaceView, meta: { legacy: false } },
    { path: "/commit", name: "commit", component: CommitView, meta: { legacy: false } },
    { path: "/history", name: "history", component: HistoryView, meta: { legacy: false } },
    { path: "/log", name: "log", component: CmdLogView, meta: { legacy: false } },
    { path: "/conflict", name: "conflict", component: ConflictView, meta: { legacy: false } },
    { path: "/settings", name: "settings", component: SettingsView, meta: { legacy: false } },
    { path: "/repo", name: "repo", component: RepoView, meta: { legacy: false } },
    // The node is part of the address; the old addresses go to the node last used (the local one at first).
    { path: "/server", redirect: () => `/server/${encodeURIComponent(useServerStore().nodeId)}` },
    { path: "/server/repo/:name", redirect: (to) => `/server/local/repo/${String(to.params.name)}` },
    { path: "/server/:node", name: "server", component: ServerView, meta: { legacy: false } },
    { path: "/server/:node/people", name: "server-people", component: ServerPeopleView, meta: { legacy: false } },
    { path: "/server/:node/verify", name: "server-verify", component: ServerVerifyView, meta: { legacy: false } },
    { path: "/server/:node/repo/:name", name: "server-repo", component: ServerRepoView, meta: { legacy: false } },
  ],
});

// The three work views need a working copy; without one the welcome page takes over.
router.beforeEach((to) => {
  const ws = useWorkspaceStore();
  if (ws.loaded && ws.list.length === 0 && ["workspace", "commit", "history", "conflict"].includes(String(to.name))) {
    return { name: "welcome" };
  }
  return true;
});

export default router;
