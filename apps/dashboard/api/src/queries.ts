// spec: REQ-DASHBOARD-PMGN, REQ-DASHBOARD-962Y
// Runs the query templates of `schema/templates/queries` (ADR-S22Y). No metric is defined here.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ClickHouse } from './clickhouse.ts';

/** The unique-visitor aggregate of the rollups; the same as in `schema/migrate/src/render.ts`. */
export const UNIQ = 'uniqCombined64';

const DIR = join(dirname(fileURLToPath(import.meta.url)), '..', 'queries');

/** The template with its comments dropped and its placeholders filled. */
export function render(template: string, database: string): string {
  return template
    .split('\n')
    .filter((l) => !l.trimStart().startsWith('--'))
    .join('\n')
    .replaceAll('{{database}}', database)
    .replaceAll('{{uniq}}', UNIQ)
    .trim();
}

export interface Totals { views: number; custom_events: number; visitors: number }
export interface VisitTotals { visits: number; bounces: number; duration_ms: number }
export interface HourPoint { hour: string; views: number; custom_events: number; visitors: number }
export interface DayPoint { day: string; views: number; custom_events: number; visitors: number }
export interface PageRow { path: string; views: number; visitors: number }
export interface ReferrerRow { referrer: string; views: number; visitors: number }
export interface CountryRow { country: string; views: number; visitors: number }
export interface VisitPageRow { path: string; visits: number; bounces: number }
export interface LastEvent { last_event: string; events: number }

/** One site and the days `[from, to]`, both included, as days since 1970-01-01. */
export interface Range {
  site: string;
  from: number;
  to: number;
}

const SQL_DAY_MS = 86_400_000;
const at = (day: number) => `${new Date(day * SQL_DAY_MS).toISOString().slice(0, 10)} 00:00:00`;

export class Queries {
  readonly #templates = new Map<string, string>();

  constructor(
    private readonly clickhouse: ClickHouse,
    private readonly database: string,
  ) {}

  #sql(name: string): string {
    let sql = this.#templates.get(name);
    if (sql === undefined) {
      sql = render(readFileSync(join(DIR, `${name}.sql`), 'utf8'), this.database);
      this.#templates.set(name, sql);
    }
    return sql;
  }

  #run<T>(name: string, range: Range, limit?: number): Promise<T[]> {
    // The templates take [from, to), so the end is the day after the last one.
    const params: Record<string, string | number> = { site: range.site, from: at(range.from), to: at(range.to + 1) };
    if (limit !== undefined) params.limit = limit;
    return this.clickhouse.select<T>(this.#sql(name), params);
  }

  async totals(r: Range): Promise<Totals> {
    return (await this.#run<Totals>('totals', r))[0] ?? { views: 0, custom_events: 0, visitors: 0 };
  }
  async visitTotals(r: Range): Promise<VisitTotals> {
    return (await this.#run<VisitTotals>('visit_totals', r))[0] ?? { visits: 0, bounces: 0, duration_ms: 0 };
  }
  byHour(r: Range): Promise<HourPoint[]> {
    return this.#run('traffic_by_hour', r);
  }
  byDay(r: Range): Promise<DayPoint[]> {
    return this.#run('traffic_by_day', r);
  }
  pages(r: Range, limit: number): Promise<PageRow[]> {
    return this.#run('top_pages', r, limit);
  }
  referrers(r: Range, limit: number): Promise<ReferrerRow[]> {
    return this.#run('top_referrers', r, limit);
  }
  countries(r: Range, limit: number): Promise<CountryRow[]> {
    return this.#run('top_countries', r, limit);
  }
  entryPages(r: Range, limit: number): Promise<VisitPageRow[]> {
    return this.#run('entry_pages', r, limit);
  }
  exitPages(r: Range, limit: number): Promise<VisitPageRow[]> {
    return this.#run('exit_pages', r, limit);
  }

  /** The newest stored event of a site, or undefined when it has none. */
  async lastEvent(site: string): Promise<string | undefined> {
    const row = (await this.clickhouse.select<LastEvent>(this.#sql('last_event'), { site }))[0];
    return row && row.events > 0 ? row.last_event : undefined;
  }
}
