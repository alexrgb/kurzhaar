#!/usr/bin/env node
import { start } from './app.ts';
import { ConfigError, loadConfig } from './config.ts';
import { buildDocument, render } from './openapi.ts';

const usage = `usage:
  kurzhaar-dashboard-api serve        run the service (KURZHAAR_DASHBOARD_POSTGRES_URL,
                                      KURZHAAR_DASHBOARD_CLICKHOUSE_URL, KURZHAAR_DASHBOARD_CLICKHOUSE_USER,
                                      KURZHAAR_DASHBOARD_CLICKHOUSE_PASSWORD, KURZHAAR_DASHBOARD_CLICKHOUSE_DATABASE,
                                      KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY, KURZHAAR_DASHBOARD_LISTEN)
  kurzhaar-dashboard-api openapi      print the OpenAPI document
  kurzhaar-dashboard-api healthcheck  exit 0 when the service on this host is ready (KURZHAAR_DASHBOARD_LISTEN)`;

const [cmd] = process.argv.slice(2);

try {
  if (cmd === 'healthcheck') {
    // For images without curl: ask the service listening on this host for /readyz.
    const port = (process.env.KURZHAAR_DASHBOARD_LISTEN ?? '0.0.0.0:8091').split(':').pop();
    const res = await fetch(`http://127.0.0.1:${port}/readyz`, { signal: AbortSignal.timeout(3000) }).catch(() => undefined);
    process.exit(res?.ok ? 0 : 1);
  } else if (cmd === 'openapi') {
    process.stdout.write(render(await buildDocument()));
  } else if (cmd === 'serve') {
    await start(loadConfig());
  } else {
    console.error(usage);
    process.exit(2);
  }
} catch (e) {
  // A driver error may quote the connection string; print only its message.
  console.error(`kurzhaar-dashboard-api: ${e instanceof ConfigError ? e.message : (e as Error).message}`);
  process.exit(1);
}
