// spec: REQ-DASHBOARD-XPJ4
// The sites the dashboard may name: the view `service_sites` of the admin database, read with
// a login that can read nothing else.
import { Inject, Injectable, Logger, type OnModuleDestroy } from '@nestjs/common';
import pg from 'pg';

export interface Site {
  id: string;
  name: string;
  timezone: string;
}

export const SITES = Symbol('Sites');

export interface Sites {
  list(): Promise<Site[]>;
  find(id: string): Promise<Site | undefined>;
}

export class SitesUnavailable extends Error {}

/** The same shape the admin database checks for a site id. */
export const SITE_ID = /^[a-z0-9][a-z0-9_-]{0,63}$/;

export const POOL = Symbol('pg.Pool');

@Injectable()
export class PgSites implements Sites, OnModuleDestroy {
  readonly #logger = new Logger('sites');
  constructor(@Inject(POOL) private readonly pool: pg.Pool) {}

  async list(): Promise<Site[]> {
    return this.#read('SELECT id, name, timezone FROM service_sites ORDER BY name, id', []);
  }

  async find(id: string): Promise<Site | undefined> {
    if (!SITE_ID.test(id)) return undefined;
    return (await this.#read('SELECT id, name, timezone FROM service_sites WHERE id = $1', [id]))[0];
  }

  async #read(sql: string, values: string[]): Promise<Site[]> {
    try {
      return (await this.pool.query<Site>(sql, values)).rows;
    } catch (e) {
      // A driver error may quote the connection string.
      this.#logger.error(`cannot read the sites: ${(e as { code?: string }).code ?? 'postgres unavailable'}`);
      throw new SitesUnavailable();
    }
  }

  async onModuleDestroy(): Promise<void> {
    await this.pool.end();
  }
}
