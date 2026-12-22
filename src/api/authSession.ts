// Shares login / certificate answers between concurrent requests. Credentials live in memory only: never stored, never logged.
import type { Credentials } from "./types";

let clock = 0;
/** Orders "request sent" against "dialog answered". */
export const tick = () => ++clock;

/** Credentials handed to a request; `version` tells which answer of the realm they are. */
export interface Issued {
  realm: string;
  version: number;
  credentials: Credentials;
}

interface Realm {
  answer: Credentials | null;
  version: number;
  /** A request has succeeded with `answer`. */
  confirmed: boolean;
  /** The dialog for this realm is being prepared or is open. */
  pending: Promise<Issued | null> | null;
  cancelledAt: number;
}

const realms = new Map<string, Realm>();

function realmState(realm: string): Realm {
  let s = realms.get(realm);
  if (!s) realms.set(realm, (s = { answer: null, version: 0, confirmed: false, pending: null, cancelledAt: 0 }));
  return s;
}

/**
 * Record a refusal. Callers that go on to their next request as soon as this one fails (same microtask chain,
 * no user action in between) belong to the refused operation too, so the mark is moved past them.
 */
function refuse(mark: () => void) {
  mark();
  setTimeout(mark, 0);
}

/**
 * Credentials to retry with after `auth_required`, or null when the request must fail.
 * `used` is what the rejected attempt carried. `ask` opens the login dialog: `username` is the rejected one,
 * `wrong` says the user's latest answer was refused (a password that used to work is not "wrong").
 */
export function loginFor(
  realm: string,
  used: Issued | null,
  startedAt: number,
  ask: (username: string | undefined, wrong: boolean) => Promise<Credentials | null>,
): Promise<Issued | null> {
  const s = realmState(realm);
  if (startedAt < s.cancelledAt) return Promise.resolve(null);
  if (s.pending) return s.pending;
  const mine = used?.realm === realm ? used : null;
  if (s.answer && s.version > (mine?.version ?? 0)) return Promise.resolve({ realm, version: s.version, credentials: s.answer });
  const wrong = mine?.version === s.version && !s.confirmed;
  s.answer = null;
  s.pending = ask(mine?.credentials.username, wrong)
    .then((credentials) => {
      if (!credentials) {
        refuse(() => (s.cancelledAt = tick()));
        return null;
      }
      s.answer = credentials;
      s.confirmed = false;
      return { realm, version: ++s.version, credentials };
    })
    .finally(() => (s.pending = null));
  return s.pending;
}

export function loginSucceeded(used: Issued) {
  const s = realmState(used.realm);
  if (s.version === used.version) s.confirmed = true;
}

/** The saved login of `realm` was removed: drop the copy in memory too. */
export function forgetLogin(realm: string) {
  const s = realmState(realm);
  s.answer = null;
  s.confirmed = false;
  s.version++;
}

interface Cert {
  pending: Promise<boolean> | null;
  trustedAt: number;
  rejectedAt: number;
}

const certs = new Map<string, Cert>();

/**
 * Whether to retry after `cert_untrusted`. `ask` opens the certificate dialog (and records the trust);
 * requests for the same certificate share its answer.
 */
export function trustFor(key: string, startedAt: number, sentAt: number, ask: () => Promise<boolean>): Promise<boolean> {
  let s = certs.get(key);
  if (!s) certs.set(key, (s = { pending: null, trustedAt: 0, rejectedAt: 0 }));
  const c = s;
  if (startedAt < c.rejectedAt) return Promise.resolve(false);
  if (c.pending) return c.pending;
  if (sentAt < c.trustedAt) return Promise.resolve(true);
  c.pending = ask()
    .then((trusted) => {
      if (trusted) c.trustedAt = tick();
      else refuse(() => (c.rejectedAt = tick()));
      return trusted;
    })
    .finally(() => (c.pending = null));
  return c.pending;
}
