// spec: REQ-DASHBOARD-XPJ4
// A minimal ClickHouse HTTP client for SELECTs with query parameters. The account can only
// select; the answer of a failing query is logged, never returned.
import { Logger } from '@nestjs/common';
import type { DashboardConfig } from './config.ts';

/** Limits of every query, enforced by ClickHouse. */
const SETTINGS = { max_execution_time: '10', max_memory_usage: '1000000000' };
const TIMEOUT_MS = 15_000;

export class QueryFailed extends Error {}

export class ClickHouse {
  readonly #logger = new Logger('clickhouse');
  readonly #url: string;
  readonly #headers: Record<string, string>;

  constructor(settings: DashboardConfig['clickhouse']) {
    this.#url = settings.url.expose();
    this.#headers = {};
    if (settings.user) this.#headers['X-ClickHouse-User'] = settings.user;
    if (settings.password) this.#headers['X-ClickHouse-Key'] = settings.password.expose();
  }

  /** Runs a SELECT; every value travels as a query parameter, never inside the SQL. */
  async select<T>(sql: string, params: Record<string, string | number>): Promise<T[]> {
    const url = new URL(this.#url);
    for (const [k, v] of Object.entries(SETTINGS)) url.searchParams.set(k, v);
    url.searchParams.set('default_format', 'JSONEachRow');
    url.searchParams.set('output_format_json_quote_64bit_integers', '0');
    for (const [k, v] of Object.entries(params)) url.searchParams.set(`param_${k}`, String(v));
    let text: string;
    try {
      const res = await fetch(url, { method: 'POST', headers: this.#headers, body: sql, signal: AbortSignal.timeout(TIMEOUT_MS) });
      text = await res.text();
      if (!res.ok) {
        // A server answer is safe to log; it holds no connection detail.
        this.#logger.error(`a query failed: ${res.status} ${text.trim().slice(0, 300)}`);
        throw new QueryFailed();
      }
    } catch (e) {
      if (!(e instanceof QueryFailed)) this.#logger.error('cannot read from ClickHouse');
      throw new QueryFailed();
    }
    return text
      .split('\n')
      .filter(Boolean)
      .map((l) => JSON.parse(l) as T);
  }
}
