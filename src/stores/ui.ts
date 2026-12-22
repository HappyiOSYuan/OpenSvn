import { defineStore } from "pinia";
import { nextTick, reactive, ref } from "vue";
import type { CertInfo, Credentials } from "../api/types";

export type CertDecision = "reject" | "once" | "permanent";

export const useUiStore = defineStore("ui", () => {
  // ---- checkout dialog ----
  const checkout = reactive({
    open: false,
    phase: "form" as "form" | "running" | "cancelling",
    url: "",
    dest: "",
    revMode: "head" as "head" | "rev",
    rev: "",
    error: "",
    filesDone: 0,
    currentFile: "",
    /** From the repository browser: the address is fixed, the title says what is checked out and there is a depth. */
    fromRepo: false,
    fixedUrl: false,
    title: "",
    nameHint: "",
    depth: "infinity" as "infinity" | "files" | "immediates" | "empty",
    headRev: null as number | null,
  });

  function openCheckout() {
    checkout.open = true;
    checkout.phase = "form";
    checkout.error = "";
    checkout.filesDone = 0;
    checkout.currentFile = "";
    checkout.fromRepo = false;
    checkout.fixedUrl = false;
    checkout.title = "";
    checkout.nameHint = "";
    checkout.depth = "infinity";
    checkout.headRev = null;
  }

  // ---- login dialog ----
  const auth = reactive({
    open: false,
    server: "",
    realm: "",
    username: "",
    password: "",
    remember: true,
    error: "",
    /** Set when svn had a saved password for this realm and the server still asked for a login. */
    savedUser: "",
  });
  /** Dialog requests wait their turn: only the first one is on screen, each gets its own answer. */
  function dialogQueue<O, A>(state: { open: boolean }, fill: (opts: O) => void) {
    const waiting: { opts: O; resolve: (a: A) => void }[] = [];
    function show() {
      fill(waiting[0].opts);
      state.open = true;
    }
    return {
      ask(opts: O): Promise<A> {
        return new Promise((resolve) => {
          waiting.push({ opts, resolve });
          if (waiting.length === 1) show();
        });
      },
      answer(a: A) {
        if (!state.open) return;
        state.open = false;
        waiting.shift()?.resolve(a);
        // A tick later, so the dialog sees "closed" first and resets itself.
        if (waiting.length) void nextTick(show);
      },
    };
  }

  const authQueue = dialogQueue<{ server: string; realm: string; username?: string; error?: string; savedUser?: string }, Credentials | null>(auth, (opts) => {
    auth.server = opts.server;
    auth.realm = opts.realm;
    auth.username = opts.username ?? auth.username;
    auth.password = "";
    auth.error = opts.error ?? "";
    auth.savedUser = opts.savedUser ?? "";
    if (auth.savedUser && !opts.username) auth.username = auth.savedUser;
  });
  const requestAuth = authQueue.ask;
  function submitAuth() {
    authQueue.answer({ username: auth.username, password: auth.password, remember: auth.remember });
  }
  function cancelAuth() {
    authQueue.answer(null);
  }

  // ---- certificate dialog ----
  const cert = reactive({ open: false, info: null as CertInfo | null });
  const certQueue = dialogQueue<CertInfo, CertDecision>(cert, (info) => {
    cert.info = info;
  });
  const requestCert = certQueue.ask;
  const answerCert = certQueue.answer;

  // ---- sidebar: the user's choice; below 1100px it is a rail whatever this says ----
  const SIDEBAR_KEY = "opensvn.sidebar.collapsed";
  const sidebarCollapsed = ref(localStorage.getItem(SIDEBAR_KEY) === "1");
  function toggleSidebar() {
    sidebarCollapsed.value = !sidebarCollapsed.value;
    localStorage.setItem(SIDEBAR_KEY, sidebarCollapsed.value ? "1" : "0");
  }

  return {
    checkout,
    openCheckout,
    auth,
    requestAuth,
    submitAuth,
    cancelAuth,
    cert,
    requestCert,
    answerCert,
    sidebarCollapsed,
    toggleSidebar,
  };
});
