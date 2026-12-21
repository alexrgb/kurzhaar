// spec: REQ-WEB-NC60, REQ-WEB-4BVA
import { Failed, Unauthorized, type Session } from '@kurzhaar/web-shared/session';
import type { Report, Row, Series, Site, Summary } from './types.ts';

export { siblingOrigin, Unauthorized, Failed } from '@kurzhaar/web-shared/session';

export interface Api {
  sites(): Promise<Site[]>;
  freshness(site: string): Promise<string | null>;
  summary(site: string, from: string, to: string, signal?: AbortSignal): Promise<Summary>;
  report(site: string, from: string, to: string, interval: 'hour' | 'day', signal?: AbortSignal): Promise<Report>;
}

/** The reads of the dashboard backend; the session renews itself once when a read answers 401. */
export function createApi(appApi: string, session: Pick<Session, 'call'>): Api {
  async function read<T>(path: string, signal?: AbortSignal): Promise<T> {
    const res = await session.call(`${appApi}/dashboard/v1${path}`, { signal });
    if (!res.ok) throw new Failed(`The server answered ${res.status}.`, res.status);
    return (await res.json()) as T;
  }

  const q = (site: string) => `/sites/${encodeURIComponent(site)}`;

  return {
    sites: () => read<Site[]>('/sites'),
    async freshness(site) {
      return (await read<{ lastEventAt: string | null }>(`${q(site)}/freshness`)).lastEventAt;
    },
    summary: (site, from, to, signal) => read<Summary>(`${q(site)}/stats/summary?from=${from}&to=${to}`, signal),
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
