// spec: REQ-DASHBOARD-KMCX
// The OpenAPI document of the dashboard API, generated from the controllers (ADR-KHRB). It is
// committed as contracts/openapi/dashboard-api.json; `pnpm openapi` rewrites it and a test fails
// when the two differ.
import 'reflect-metadata';
import { NestFactory } from '@nestjs/core';
import { DocumentBuilder, SwaggerModule, type OpenAPIObject } from '@nestjs/swagger';
import { AppModule } from './app.module.ts';
import { loadConfig } from './config.ts';

/** Builds the document without a database: the app is created but never started. */
export async function buildDocument(): Promise<OpenAPIObject> {
  const config = loadConfig({
    KURZHAAR_DASHBOARD_POSTGRES_URL: 'postgres://unused@localhost/unused',
    KURZHAAR_DASHBOARD_CLICKHOUSE_URL: 'http://localhost:8123',
    KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY: '00'.repeat(32),
  });
  const app = await NestFactory.create(AppModule.forRoot(config, () => 0), { logger: false, preview: true });
  try {
    const info = new DocumentBuilder()
      .setTitle('Kurzhaar dashboard API')
      .setDescription(
        'Read-only statistics for the signed-in users of the dashboard. It accepts the kz_access cookie that the admin API sets ' +
          'when a user signs in; there is no sign-in here. Reports, names, parameters and limits are those of the public API; dates are UTC.',
      )
      .setVersion('v1')
      .addCookieAuth('kz_access', { type: 'apiKey', in: 'cookie', name: 'kz_access' }, 'session')
      .build();
    return SwaggerModule.createDocument(app, info);
  } finally {
    await app.close();
  }
}

/** The document as committed: two-space JSON with a final line break. */
export function render(doc: OpenAPIObject): string {
  return `${JSON.stringify(doc, null, 2)}\n`;
}

const METHODS = ['get', 'put', 'post', 'delete', 'patch', 'head', 'options'] as const;

/** What differs between the committed and the generated document, one line per operation. */
export function drift(committed: OpenAPIObject, generated: OpenAPIObject): string[] {
  const ops = (doc: OpenAPIObject) => {
    const out = new Map<string, string>();
    for (const [path, item] of Object.entries(doc.paths ?? {})) {
      for (const m of METHODS) {
        const op = (item as Record<string, unknown>)[m];
        if (op) out.set(`${m.toUpperCase()} ${path}`, JSON.stringify(op));
      }
    }
    return out;
  };
  const a = ops(committed);
  const b = ops(generated);
  const lines: string[] = [];
  for (const k of b.keys()) if (!a.has(k)) lines.push(`added, not in the committed document: ${k}`);
  for (const k of a.keys()) if (!b.has(k)) lines.push(`removed, still in the committed document: ${k}`);
  for (const [k, v] of b) if (a.has(k) && a.get(k) !== v) lines.push(`changed: ${k}`);
  const rest = (d: OpenAPIObject) => JSON.stringify({ ...d, paths: undefined });
  if (rest(committed) !== rest(generated)) lines.push('changed: info, servers, tags or components');
  return lines;
}
