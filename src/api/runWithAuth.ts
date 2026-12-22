import { loginFor, loginSucceeded, tick, trustFor, type Issued } from "./authSession";
import { svnAuthList, svnTrustCert, toCommandError } from "./svn";
import type { Credentials } from "./types";
import { useAccessStore } from "../stores/access";
import { useUiStore } from "../stores/ui";
import { t } from "../i18n";

/** Pull `https://host:port` out of an svn realm like `<https://host:8443> Realm name`. */
export function serverFromRealm(realm: string | null | undefined): string {
  const m = realm?.match(/<([^>]+)>/);
  return m ? m[1] : (realm ?? "");
}

/**
 * Run a network command; on `auth_required` ask for credentials and retry,
 * on `cert_untrusted` ask whether to trust the certificate (svn_trust_cert) and retry.
 * `fn` receives the credentials collected so far (undefined on the first attempt).
 * Concurrent commands share one dialog per realm / certificate, and an accepted login is reused from memory (authSession.ts).
 * on `client_cert_required` / `client_cert_rejected` ask for a client certificate (it is saved, then the command runs again).
 * Rejects with the original CommandError when the user cancels or on any other failure.
 * `opts.action` is what the certificate dialog says is being done ("检出 clearing-core/trunk").
 */
export async function runWithAuth<T>(fn: (credentials?: Credentials) => Promise<T>, opts: { action?: string } = {}): Promise<T> {
  const ui = useUiStore();
  const access = useAccessStore();
  let certTries = 0;
  let used: Issued | null = null;
  const startedAt = tick();
  for (let attempt = 0; attempt < 6; attempt++) {
    const sentAt = tick();
    try {
      const result = await fn(used?.credentials);
      if (used) loginSucceeded(used);
      return result;
    } catch (raw) {
      const err = toCommandError(raw);
      if (err.kind === "authz_denied" && used) {
        // The server knew who it was: the login is right, it just may not do this.
        loginSucceeded(used);
        throw { ...err, account: used.credentials.username };
      }
      if (err.kind === "auth_required") {
        const realm = err.realm ?? "";
        const next: Issued | null = await loginFor(realm, used, startedAt, async (username, wrong) => {
          let savedUser = "";
          if (!wrong && realm) {
            try {
              savedUser = (await svnAuthList()).find((a) => a.realm === realm)?.username ?? "";
            } catch {
              savedUser = "";
            }
          }
          return ui.requestAuth({ server: serverFromRealm(realm), realm, username, error: wrong ? t("用户名或密码错误") : "", savedUser });
        });
        if (!next) throw err;
        used = next;
        continue;
      }
      if (err.kind === "cert_untrusted" && err.cert) {
        const info = err.cert;
        const trusted = await trustFor(`${info.host}\n${info.fingerprint}`, startedAt, sentAt, async () => {
          const decision = await ui.requestCert(info);
          if (decision === "reject") return false;
          await svnTrustCert(info.host, info.fingerprint, decision === "permanent");
          return true;
        });
        if (!trusted) throw err;
        continue;
      }
      if ((err.kind === "client_cert_required" || err.kind === "client_cert_rejected") && err.server && certTries++ < 3) {
        const entry = await access.requestCert({ server: err.server, action: opts.action, rejected: err.kind === "client_cert_rejected" ? err : null, since: sentAt });
        if (!entry) throw err;
        continue;
      }
      throw err;
    }
  }
  throw new Error("authentication retries exhausted");
}
