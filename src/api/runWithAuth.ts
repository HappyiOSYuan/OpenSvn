import { svnAuthList, svnTrustCert, toCommandError } from "./svn";
import type { Credentials } from "./types";
import { useAccessStore } from "../stores/access";
import { useUiStore } from "../stores/ui";

/** Pull `https://host:port` out of an svn realm like `<https://host:8443> Realm name`. */
export function serverFromRealm(realm: string | null | undefined): string {
  const m = realm?.match(/<([^>]+)>/);
  return m ? m[1] : (realm ?? "");
}

/**
 * Run a network command; on `auth_required` ask for credentials and retry,
 * on `cert_untrusted` ask whether to trust the certificate (svn_trust_cert) and retry.
 * `fn` receives the credentials collected so far (undefined on the first attempt).
 * on `client_cert_required` / `client_cert_rejected` ask for a client certificate (it is saved, then the command runs again).
 * Rejects with the original CommandError when the user cancels or on any other failure.
 * `opts.action` is what the certificate dialog says is being done ("检出 clearing-core/trunk").
 */
export async function runWithAuth<T>(fn: (credentials?: Credentials) => Promise<T>, opts: { action?: string } = {}): Promise<T> {
  const ui = useUiStore();
  const access = useAccessStore();
  let certTries = 0;
  let credentials: Credentials | undefined;
  for (let attempt = 0; attempt < 6; attempt++) {
    try {
      return await fn(credentials);
    } catch (raw) {
      const err = toCommandError(raw);
      if (err.kind === "auth_required") {
        const retrying = credentials !== undefined;
        let savedUser = "";
        if (!retrying && err.realm) {
          try {
            savedUser = (await svnAuthList()).find((a) => a.realm === err.realm)?.username ?? "";
          } catch {
            savedUser = "";
          }
        }
        const answered = await ui.requestAuth({
          server: serverFromRealm(err.realm),
          realm: err.realm ?? "",
          username: credentials?.username,
          error: retrying ? "用户名或密码错误" : "",
          savedUser,
        });
        if (!answered) throw err;
        credentials = answered;
        continue;
      }
      if (err.kind === "cert_untrusted" && err.cert) {
        const decision = await ui.requestCert(err.cert);
        if (decision === "reject") throw err;
        await svnTrustCert(err.cert.host, err.cert.fingerprint, decision === "permanent");
        continue;
      }
      if ((err.kind === "client_cert_required" || err.kind === "client_cert_rejected") && err.server && certTries++ < 3) {
        const entry = await access.requestCert({ server: err.server, action: opts.action, rejected: err.kind === "client_cert_rejected" ? err : null });
        if (!entry) throw err;
        continue;
      }
      throw err;
    }
  }
  throw new Error("authentication retries exhausted");
}
