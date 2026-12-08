import 'reflect-metadata';
import type { Server } from 'node:http';
import type { INestApplication } from '@nestjs/common';
import { NestFactory } from '@nestjs/core';
import { AppModule } from './app.module.ts';
import type { AdminConfig } from './config.ts';
import { Metrics } from './metrics.ts';

export interface Running {
  app: INestApplication;
  metrics: Metrics;
  metricsServer: Server;
  close(): Promise<void>;
}

/** Starts the service: the HTTP listener, the metrics listener and the jobs. */
export async function start(config: AdminConfig, clock: () => number = Date.now): Promise<Running> {
  const metrics = new Metrics();
  const app = await NestFactory.create(AppModule.forRoot(config, metrics, clock), {
    logger: ['log', 'warn', 'error'],
  });
  app.enableShutdownHooks();
  await app.listen(config.listen.port, config.listen.host);
  const metricsServer = await metrics.serve(config.metricsListen);
  return {
    app,
    metrics,
    metricsServer,
    async close() {
      await new Promise((r) => metricsServer.close(r));
      await app.close();
    },
  };
}
