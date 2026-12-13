// spec: REQ-WEB-BP8X
// spec: REQ-WEB-NC60
import type { Me, Report, Row, Series, Site, Summary } from './types.ts';

/** The host of a sibling service: `app.example.org:8443` -> `app-api.example.org:8443`. */
export function siblingOrigin(location: { protocol: string; host: string }, name: string): string {
  const host = location.host.replace(/^app\./, `${name}.`);
  return `${location.protocol}//${host}`;
}

export class Unauthorized extends Error {}
export class Failed extends Error {}

export interface Api {
  me(): Promise<Me | undefined>;
  signIn(email: string, password: string): Promise<'ok' | 'wrong' | 'throttled'>;
  signOut(): Promise<void>;
  sites(): Promise<Site[]>;
  freshness(site: string): Promise<string | null>;
  report(site: string, from: string, to: string, interval: 'hour' | 'day', signal?: AbortSignal): Promise<Report>;
}

type Fetch = typeof fetch;

export function createApi(origins: { app: string; admin: string }, doFetch: Fetch = (...a) => fetch(...a)): Api {
  const CSRF = { 'content-type': 'application/json', 'x-kurzhaar-csrf': '1' };

  async function refresh(): Promise<boolean> {
    const res = await doFetch(`${origins.admin}/admin/v1/auth/refresh`, { method: 'POST', credentials: 'include', headers: CSRF }).catch(() => undefined);
    return res?.ok === true;
  }

  /** A read of the dashboard backend; an expired session is renewed once. */
  async function read<T>(path: string, signal?: AbortSignal): Promise<T> {
    for (let attempt = 0; ; attempt++) {
      let res: Response;
      try {
        res = await doFetch(`${origins.app}/dashboard/v1${path}`, { credentials: 'include', signal });
      } catch (e) {
        if (signal?.aborted) throw e;
        throw new Failed('The server cannot be reached.');
      }
      if (res.status === 401) {
        if (attempt === 0 && (await refresh())) continue;
        throw new Unauthorized();
      }
      if (!res.ok) throw new Failed(`The server answered ${res.status}.`);
      return (await res.json()) as T;
    }
  }

  const q = (site: string) => `/sites/${encodeURIComponent(site)}`;

  return {
    async me() {
      for (let attempt = 0; attempt < 2; attempt++) {
        const res = await doFetch(`${origins.admin}/admin/v1/me`, { credentials: 'include' }).catch(() => undefined);
        if (res?.ok) return (await res.json()) as Me;
        if (res?.status === 401 && attempt === 0 && (await refresh())) continue;
        if (res === undefined) throw new Failed('The server cannot be reached.');
        return undefined;
      }
      return undefined;
    },
    async signIn(email, password) {
      const res = await doFetch(`${origins.admin}/admin/v1/auth/sign-in`, {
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
      await doFetch(`${origins.admin}/admin/v1/auth/sign-out`, { method: 'POST', credentials: 'include', headers: CSRF }).catch(() => undefined);
    },
    sites: () => read<Site[]>('/sites'),
    async freshness(site) {
      return (await read<{ lastEventAt: string | null }>(`${q(site)}/freshness`)).lastEventAt;
    },
    async report(site, from, to, interval, signal) {
      const range = `from=${from}&to=${to}`;
      const [summary, series, pages, entryPages, exitPages, referrers, countries] = await Promise.all([
        read<Summary>(`${q(site)}/stats/summary?${range}`, signal),
        read<Series>(`${q(site)}/stats/timeseries?${range}&interval=${interval}`, signal),
        read<{ rows: Row[] }>(`${q(site)}/stats/pages?${range}&limit=10`, signal),
        read<{ rows: Row[] }>(`${q(site)}/stats/entry-pages?${range}&limit=10`, signal),
        read<{ rows: Row[] }>(`${q(site)}/stats/exit-pages?${range}&limit=10`, signal),
        read<{ rows: Row[] }>(`${q(site)}/stats/referrers?${range}&limit=10`, signal),
        read<{ rows: Row[] }>(`${q(site)}/stats/countries?${range}&limit=10`, signal),
      ]);
      return { summary, series, pages: pages.rows, entryPages: entryPages.rows, exitPages: exitPages.rows, referrers: referrers.rows, countries: countries.rows };
    },
  };
}
