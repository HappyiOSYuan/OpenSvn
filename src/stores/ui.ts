import { defineStore } from "pinia";
import { reactive, ref } from "vue";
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
  let authResolve: ((c: Credentials | null) => void) | null = null;

  function requestAuth(opts: { server: string; realm: string; username?: string; error?: string; savedUser?: string }): Promise<Credentials | null> {
    auth.server = opts.server;
    auth.realm = opts.realm;
    auth.username = opts.username ?? auth.username;
    auth.password = "";
    auth.error = opts.error ?? "";
    auth.savedUser = opts.savedUser ?? "";
    if (auth.savedUser && !opts.username) auth.username = auth.savedUser;
    auth.open = true;
    return new Promise((resolve) => {
      authResolve = resolve;
    });
  }
  function submitAuth() {
    const c: Credentials = { username: auth.username, password: auth.password, remember: auth.remember };
    auth.open = false;
    authResolve?.(c);
    authResolve = null;
  }
  function cancelAuth() {
    auth.open = false;
    authResolve?.(null);
    authResolve = null;
  }

  // ---- certificate dialog ----
  const cert = reactive({ open: false, info: null as CertInfo | null });
  let certResolve: ((d: CertDecision) => void) | null = null;

  function requestCert(info: CertInfo): Promise<CertDecision> {
    cert.info = info;
    cert.open = true;
    return new Promise((resolve) => {
      certResolve = resolve;
    });
  }
  function answerCert(d: CertDecision) {
    cert.open = false;
    certResolve?.(d);
    certResolve = null;
  }

  const sidebarCompact = ref(false);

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
    sidebarCompact,
  };
});
