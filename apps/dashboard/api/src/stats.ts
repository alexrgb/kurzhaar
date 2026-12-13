// spec: REQ-DASHBOARD-PMGN, REQ-DASHBOARD-962Y
// The sites and the statistics of one site. Same names, parameters and limits as the public API
// (ADR-12D0), without API keys: the session decides who may ask.
import { applyDecorators, Controller, Get, HttpException, Inject, Param, Query } from '@nestjs/common';
import { ApiCookieAuth, ApiOkResponse, ApiParam, ApiQuery, ApiResponse, ApiTags } from '@nestjs/swagger';
import { QueryFailed } from './clickhouse.ts';
import { formatDay, parseDay } from './dates.ts';
import { Queries, type Range } from './queries.ts';
import { COUNTRY_ROWS, ERROR, FRESHNESS, PAGE_ROWS, REFERRER_ROWS, SERIES, SITE, SUMMARY, VISIT_PAGE_ROWS } from './schemas.ts';
import { SITES, SitesUnavailable, type Site, type Sites } from './sites.ts';

export const QUERIES = Symbol('Queries');

/** Days one request may cover; an hourly series covers fewer. */
export const MAX_DAYS = 400;
export const MAX_HOURLY_DAYS = 31;
export const DEFAULT_LIMIT = 10;
export const MAX_LIMIT = 1000;

const fail = (status: number, message: string) => new HttpException({ statusCode: status, message }, status);

type Params = Record<string, string | undefined>;

function range(site: string, q: Params): Range {
  const from = parseDay(q.from);
  const to = parseDay(q.to);
  if (from === undefined) throw fail(400, 'from must be a date, YYYY-MM-DD');
  if (to === undefined) throw fail(400, 'to must be a date, YYYY-MM-DD');
  if (to < from) throw fail(400, 'to must not be before from');
  if (to - from + 1 > MAX_DAYS) throw fail(400, 'a range covers at most 400 days');
  return { site, from, to };
}

function limit(q: Params): number {
  if (q.limit === undefined) return DEFAULT_LIMIT;
  const n = /^\d{1,4}$/.test(q.limit) ? Number(q.limit) : NaN;
  if (!(n >= 1 && n <= MAX_LIMIT)) throw fail(400, 'limit must be a number from 1 to 1000');
  return n;
}

const RANGE = applyDecorators(
  ApiQuery({ name: 'from', required: true, description: 'First day, YYYY-MM-DD, UTC' }),
  ApiQuery({ name: 'to', required: true, description: 'Last day, included, YYYY-MM-DD, UTC; at most 400 days' }),
);
const LIMIT = ApiQuery({ name: 'limit', required: false, description: 'Rows to return, 1 to 1000; 10 by default' });
const SITE_PARAM = ApiParam({ name: 'site', description: 'Site id' });
const ERRORS = applyDecorators(
  ApiResponse({ status: 400, schema: ERROR, description: 'A parameter is missing or wrong' }),
  ApiResponse({ status: 401, schema: ERROR, description: 'Not signed in' }),
  ApiResponse({ status: 404, schema: ERROR, description: 'No such site' }),
  ApiResponse({ status: 502, schema: ERROR, description: 'The statistics could not be read' }),
  ApiResponse({ status: 503, schema: ERROR, description: 'The sites cannot be read right now' }),
);

@Controller('dashboard/v1/sites')
@ApiTags('statistics')
@ApiCookieAuth('session')
export class StatsController {
  constructor(
    @Inject(SITES) private readonly sites: Sites,
    @Inject(QUERIES) private readonly queries: Queries,
  ) {}

  /** A site the dashboard may name; a deleted or unknown one is 404. */
  async #site(id: string): Promise<Site> {
    try {
      const site = await this.sites.find(id);
      if (!site) throw fail(404, 'no such site');
      return site;
    } catch (e) {
      if (e instanceof SitesUnavailable) throw fail(503, 'the sites cannot be read right now');
      throw e;
    }
  }

  async #read<T>(f: () => Promise<T>): Promise<T> {
    try {
      return await f();
    } catch (e) {
      if (e instanceof QueryFailed) throw fail(502, 'the statistics could not be read');
      throw e;
    }
  }

  @Get()
  @ApiOkResponse({ schema: { type: 'array', items: SITE } })
  @ApiResponse({ status: 401, schema: ERROR, description: 'Not signed in' })
  @ApiResponse({ status: 503, schema: ERROR, description: 'The sites cannot be read right now' })
  async list(): Promise<Site[]> {
    try {
      return await this.sites.list();
    } catch (e) {
      if (e instanceof SitesUnavailable) throw fail(503, 'the sites cannot be read right now');
      throw e;
    }
  }

  // spec: REQ-DASHBOARD-962Y
  @Get(':site/freshness')
  @SITE_PARAM
  @ApiOkResponse({ schema: FRESHNESS })
  @ERRORS
  async freshness(@Param('site') id: string): Promise<{ lastEventAt: string | null }> {
    const site = await this.#site(id);
    const last = await this.#read(() => this.queries.lastEvent(site.id));
    // ClickHouse prints UTC as `YYYY-MM-DD HH:MM:SS.mmm`.
    return { lastEventAt: last === undefined ? null : `${last.replace(' ', 'T')}Z` };
  }

  @Get(':site/stats/summary')
  @SITE_PARAM
  @RANGE
  @ApiOkResponse({ schema: SUMMARY })
  @ERRORS
  async summary(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    const r = range(site.id, q);
    const totals = await this.#read(() => this.queries.totals(r));
    const v = await this.#read(() => this.queries.visitTotals(r));
    return {
      visitors: totals.visitors,
      views: totals.views,
      customEvents: totals.custom_events,
      visits: v.visits,
      bounceRate: v.visits === 0 ? 0 : v.bounces / v.visits,
      avgVisitDurationMs: v.visits === 0 ? 0 : Math.floor(Math.max(v.duration_ms, 0) / v.visits),
    };
  }

  @Get(':site/stats/timeseries')
  @SITE_PARAM
  @RANGE
  @ApiQuery({ name: 'interval', required: false, description: '`day` (default) or `hour`; an hourly series covers at most 31 days' })
  @ApiOkResponse({ schema: SERIES })
  @ERRORS
  async timeseries(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    const r = range(site.id, q);
    if (q.interval !== undefined && q.interval !== 'day' && q.interval !== 'hour') throw fail(400, 'interval must be hour or day');
    if (q.interval === 'hour') {
      if (r.to - r.from + 1 > MAX_HOURLY_DAYS) throw fail(400, 'an hourly series covers at most 31 days');
      const found = new Map((await this.#read(() => this.queries.byHour(r))).map((p) => [p.hour.replace(' ', 'T').slice(0, 13), p]));
      const points = [];
      for (let d = r.from; d <= r.to; d++) {
        for (let h = 0; h < 24; h++) {
          const time = `${formatDay(d)}T${String(h).padStart(2, '0')}:00:00Z`;
          const p = found.get(time.slice(0, 13));
          points.push({ time, views: p?.views ?? 0, visitors: p?.visitors ?? 0, customEvents: p?.custom_events ?? 0 });
        }
      }
      return { interval: 'hour', points };
    }
    const found = new Map((await this.#read(() => this.queries.byDay(r))).map((p) => [p.day, p]));
    const points = [];
    for (let d = r.from; d <= r.to; d++) {
      const time = formatDay(d);
      const p = found.get(time);
      points.push({ time, views: p?.views ?? 0, visitors: p?.visitors ?? 0, customEvents: p?.custom_events ?? 0 });
    }
    return { interval: 'day', points };
  }

  @Get(':site/stats/pages')
  @SITE_PARAM
  @RANGE
  @LIMIT
  @ApiOkResponse({ schema: PAGE_ROWS })
  @ERRORS
  async pages(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    return { rows: await this.#read(() => this.queries.pages(range(site.id, q), limit(q))) };
  }

  @Get(':site/stats/entry-pages')
  @SITE_PARAM
  @RANGE
  @LIMIT
  @ApiOkResponse({ schema: VISIT_PAGE_ROWS })
  @ERRORS
  async entryPages(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    return { rows: await this.#read(() => this.queries.entryPages(range(site.id, q), limit(q))) };
  }

  @Get(':site/stats/exit-pages')
  @SITE_PARAM
  @RANGE
  @LIMIT
  @ApiOkResponse({ schema: VISIT_PAGE_ROWS })
  @ERRORS
  async exitPages(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    return { rows: await this.#read(() => this.queries.exitPages(range(site.id, q), limit(q))) };
  }

  @Get(':site/stats/referrers')
  @SITE_PARAM
  @RANGE
  @LIMIT
  @ApiOkResponse({ schema: REFERRER_ROWS })
  @ERRORS
  async referrers(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    return { rows: await this.#read(() => this.queries.referrers(range(site.id, q), limit(q))) };
  }

  @Get(':site/stats/countries')
  @SITE_PARAM
  @RANGE
  @LIMIT
  @ApiOkResponse({ schema: COUNTRY_ROWS })
  @ERRORS
  async countries(@Param('site') id: string, @Query() q: Params) {
    const site = await this.#site(id);
    return { rows: await this.#read(() => this.queries.countries(range(site.id, q), limit(q))) };
  }
}
