import 'reflect-metadata';
import type { INestApplication } from '@nestjs/common';
import { NestFactory } from '@nestjs/core';
import { AppModule } from './app.module.ts';
import type { DashboardConfig } from './config.ts';
import type { Queries } from './queries.ts';
import type { Sites } from './sites.ts';

export interface Running {
  app: INestApplication;
  close(): Promise<void>;
}

/** Starts the HTTP listener. `overrides` are for tests. */
export async function start(
  config: DashboardConfig,
  clock: () => number = Date.now,
  overrides: { sites?: Sites; queries?: Queries } = {},
): Promise<Running> {
  const app = await NestFactory.create(AppModule.forRoot(config, clock, overrides), { logger: ['log', 'warn', 'error'] });
  app.enableShutdownHooks();
  await app.listen(config.listen.port, config.listen.host);
  return { app, close: () => app.close() };
}
