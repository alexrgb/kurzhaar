// spec: REQ-WEB-BP8X
// The session of the two web apps: the access cookie is set by the admin backend and sent by the
// browser to every host of the domain, so both apps and both backends use the same calls.

export type Role = 'viewer' | 'admin' | 'owner';

export interface Me {
  id: string;
  email: string;
  role: Role;
}

/** The host of a sibling service: `app.example.org:8443` -> `admin-api.example.org:8443`. */
export function siblingOrigin(location: { protocol: string; host: string }, name: string): string {
  return `${location.protocol}//${location.host.replace(/^[^.]+\./, `${name}.`)}`;
}

/** The session is gone: the user has to sign in again. */
export class Unauthorized extends Error {}
/** The server did not answer or answered with an error. */
export class Failed extends Error {
  readonly status: number | undefined;
  constructor(message: string, status?: number) {
    super(message);
    this.status = status;
  }
}

type Fetch = typeof fetch;
const CSRF = { 'content-type': 'application/json', 'x-kurzhaar-csrf': '1' };

export interface Session {
  me(): Promise<Me | undefined>;
  signIn(email: string, password: string): Promise<'ok' | 'wrong' | 'throttled'>;
  signOut(): Promise<void>;
  /** A call with the cookie. A 401 renews the session once and repeats the call; a state change carries the CSRF header. */
  call(url: string, init?: { method?: string; body?: unknown; signal?: AbortSignal }): Promise<Response>;
}

export function createSession(adminApi: string, doFetch: Fetch = (...a) => fetch(...a)): Session {
  async function refresh(): Promise<boolean> {
    const res = await doFetch(`${adminApi}/admin/v1/auth/refresh`, { method: 'POST', credentials: 'include', headers: CSRF }).catch(() => undefined);
    return res?.ok === true;
  }

  async function call(url: string, init: { method?: string; body?: unknown; signal?: AbortSignal } = {}): Promise<Response> {
    const method = init.method ?? 'GET';
    for (let attempt = 0; ; attempt++) {
      let res: Response;
      try {
        res = await doFetch(url, {
          method,
          credentials: 'include',
          signal: init.signal,
          ...(method === 'GET' ? {} : { headers: CSRF, body: init.body === undefined ? undefined : JSON.stringify(init.body) }),
        });
      } catch (e) {
        if (init.signal?.aborted) throw e;
        throw new Failed('The server cannot be reached.');
      }
      if (res.status === 401) {
        if (attempt === 0 && (await refresh())) continue;
        throw new Unauthorized();
      }
      return res;
    }
  }

  return {
    call,
    async me() {
      try {
        const res = await call(`${adminApi}/admin/v1/me`);
        return res.ok ? ((await res.json()) as Me) : undefined;
      } catch (e) {
        if (e instanceof Unauthorized) return undefined;
        throw e;
      }
    },
    async signIn(email, password) {
      const res = await doFetch(`${adminApi}/admin/v1/auth/sign-in`, {
        method: 'POST',
        credentials: 'include',
        headers: CSRF,
        body: JSON.stringify({ email, password }),
      }).catch(() => undefined);
      if (res === undefined) throw new Failed('The server cannot be reached.');
      if (res.ok) return 'ok';
      return res.status === 429 ? 'throttled' : 'wrong';
    },
    async signOut() {
      await doFetch(`${adminApi}/admin/v1/auth/sign-out`, { method: 'POST', credentials: 'include', headers: CSRF }).catch(() => undefined);
    },
  };
}
