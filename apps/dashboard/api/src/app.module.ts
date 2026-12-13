import 'reflect-metadata';
import {
  Controller,
  Get,
  HttpCode,
  HttpException,
  Inject,
  Module,
  type DynamicModule,
} from '@nestjs/common';
import { APP_GUARD } from '@nestjs/core';
import { ApiExcludeController } from '@nestjs/swagger';
import pg from 'pg';
import { AuthGuard, CLOCK, Public, PUBLIC_KEY } from './auth.ts';
import { ClickHouse } from './clickhouse.ts';
import type { DashboardConfig } from './config.ts';
import { Queries } from './queries.ts';
import { PgSites, POOL, SITES, type Sites } from './sites.ts';
import { QUERIES, StatsController } from './stats.ts';

@Controller()
@Public()
@ApiExcludeController()
export class HealthController {
  constructor(@Inject(SITES) private readonly sites: Sites) {}

  @Get('healthz')
  @HttpCode(200)
  health(): { status: string } {
    return { status: 'ok' };
  }

  /** Ready when Postgres answers. */
  @Get('readyz')
  async ready(): Promise<{ status: string }> {
    try {
      await this.sites.list();
      return { status: 'ok' };
    } catch {
      throw new HttpException({ status: 'postgres unavailable' }, 503);
    }
  }
}

@Module({})
export class AppModule {
  /** `sites` and `queries` default to the real ones; tests pass their own. */
  static forRoot(config: DashboardConfig, clock: () => number = Date.now, overrides: { sites?: Sites; queries?: Queries } = {}): DynamicModule {
    return {
      module: AppModule,
      controllers: [HealthController, StatsController],
      providers: [
        { provide: APP_GUARD, useClass: AuthGuard },
        { provide: PUBLIC_KEY, useValue: config.sessionPublicKey },
        { provide: CLOCK, useValue: clock },
        {
          provide: POOL,
          useFactory: () => {
            const pool = new pg.Pool({ connectionString: config.postgresUrl.expose(), max: 5 });
            // An idle client that loses its connection must not crash the process.
            pool.on('error', () => undefined);
            return pool;
          },
        },
        overrides.sites ? { provide: SITES, useValue: overrides.sites } : { provide: SITES, useClass: PgSites },
        {
          provide: QUERIES,
          useValue: overrides.queries ?? new Queries(new ClickHouse(config.clickhouse), config.clickhouse.database),
        },
      ],
    };
  }
}
