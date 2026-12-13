import 'reflect-metadata';
import {
  Controller,
  Get,
  HttpCode,
  HttpException,
  Inject,
  Injectable,
  Logger,
  Module,
  type DynamicModule,
  type OnApplicationBootstrap,
  type OnModuleDestroy,
} from '@nestjs/common';
import { APP_GUARD } from '@nestjs/core';
import { ApiExcludeController } from '@nestjs/swagger';
import pg from 'pg';
import { AuthController, AuthGuard, CLOCK, COOKIE_DOMAIN, CsrfGuard, Limiters, MeController, POOL, Public, SESSION_KEY, UsersController } from './auth.ts';
import type { AdminConfig } from './config.ts';
import { Metrics } from './metrics.ts';
import { SaltJobs } from './salts.ts';
import { SitesController } from './sites.ts';
import { ApiKeysController } from './apikeys.ts';

export const CONFIG = Symbol('AdminConfig');
export { CLOCK, POOL };

@Controller()
@Public()
@ApiExcludeController()
export class HealthController {
  constructor(@Inject(POOL) private readonly pool: pg.Pool) {}

  @Get('healthz')
  @HttpCode(200)
  health(): { status: string } {
    return { status: 'ok' };
  }

  /** Ready when Postgres answers. */
  @Get('readyz')
  async ready(): Promise<{ status: string }> {
    try {
      await this.pool.query('SELECT 1');
      return { status: 'ok' };
    } catch {
      throw new HttpException({ status: 'postgres unavailable' }, 503);
    }
  }
}

/** Runs the salt jobs at start and then every interval. */
@Injectable()
export class SaltScheduler implements OnApplicationBootstrap, OnModuleDestroy {
  private timer: NodeJS.Timeout | undefined;
  private running: Promise<unknown> = Promise.resolve();

  constructor(
    @Inject(SaltJobs) private readonly jobs: SaltJobs,
    @Inject(CONFIG) private readonly config: AdminConfig,
  ) {}

  onApplicationBootstrap(): void {
    const tick = () => {
      this.running = this.running.then(() => this.jobs.run());
    };
    tick();
    this.timer = setInterval(tick, this.config.saltIntervalMs);
  }

  async onModuleDestroy(): Promise<void> {
    clearInterval(this.timer);
    await this.running;
  }
}

@Injectable()
class PoolCloser implements OnModuleDestroy {
  constructor(@Inject(POOL) private readonly pool: pg.Pool) {}
  async onModuleDestroy(): Promise<void> {
    await this.pool.end();
  }
}

@Module({})
export class AppModule {
  static forRoot(config: AdminConfig, metrics: Metrics, clock: () => number = Date.now): DynamicModule {
    const logger = new Logger('salts');
    return {
      module: AppModule,
      controllers: [HealthController, AuthController, MeController, UsersController, SitesController, ApiKeysController],
      providers: [
        // Order matters: the CSRF check runs before the session check.
        { provide: APP_GUARD, useClass: CsrfGuard },
        { provide: APP_GUARD, useClass: AuthGuard },
        { provide: CONFIG, useValue: config },
        { provide: SESSION_KEY, useValue: config.sessionKey },
        { provide: COOKIE_DOMAIN, useValue: config.cookieDomain },
        Limiters,
        { provide: CLOCK, useValue: clock },
        { provide: Metrics, useValue: metrics },
        {
          provide: POOL,
          useFactory: () => {
            const pool = new pg.Pool({ connectionString: config.databaseUrl.expose(), max: 5 });
            // An idle client that loses its connection must not crash the process.
            pool.on('error', (e) => logger.error(`postgres connection lost: ${e.message}`));
            return pool;
          },
        },
        {
          provide: SaltJobs,
          inject: [POOL],
          useFactory: (pool: pg.Pool) => new SaltJobs(pool, metrics, logger, clock),
        },
        SaltScheduler,
        PoolCloser,
      ],
    };
  }
}
