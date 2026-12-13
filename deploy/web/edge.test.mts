// Checks the web edge image on its own, against throwaway upstreams that echo what they receive.
// Needs Docker and Node 24; run from the repository root after building the image:
//   docker build -f deploy/docker/web.Dockerfile -t kurzhaar-web:edge-test .
//   node --test deploy/web/edge.test.mts
// WEB_IMAGE (default kurzhaar-web:edge-test) names the image to test.
import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import http from 'node:http';
import https from 'node:https';
import { randomBytes } from 'node:crypto';

const IMAGE = process.env.WEB_IMAGE ?? 'kurzhaar-web:edge-test';
const suffix = randomBytes(4).toString('hex');
const NETWORK = `kz-edge-${suffix}`;
const containers: string[] = [];

function docker(args: string[]): string {
  return execFileSync('docker', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

// One process playing the admin backend, the collector and the public API: it answers with the
// request it received.
const echo = `
const http = require('http');
for (const port of [8090, 8080, 8081, 8091]) {
  http.createServer((req, res) => {
    res.setHeader('content-type', 'application/json');
    res.end(JSON.stringify({ port, method: req.method, url: req.url, headers: req.headers }));
  }).listen(port);
}`;

function startEdge(env: Record<string, string>): { name: string; http: number; https: number } {
  const name = `kz-edge-web-${suffix}-${containers.length}`;
  docker([
    'run', '-d', '--name', name, '--network', NETWORK,
    '-p', '127.0.0.1::80', '-p', '127.0.0.1::443',
    ...Object.entries(env).flatMap(([k, v]) => ['-e', `${k}=${v}`]),
    IMAGE,
  ]);
  containers.push(name);
  const port = (p: number) => Number(docker(['port', name, `${p}/tcp`]).split('\n')[0].split(':').pop());
  return { name, http: port(80), https: port(443) };
}

type Reply = { status: number; headers: http.IncomingHttpHeaders; body: string; json?: any };

function request(port: number, host: string, path = '/', headers: Record<string, string> = {}, method = 'GET', tls = false): Promise<Reply> {
  return new Promise((resolve, reject) => {
    const options = { host: '127.0.0.1', port, path, method, headers: { host, ...headers }, servername: host, rejectUnauthorized: false };
    const req = (tls ? https : http).request(options, (res) => {
      let body = '';
      res.on('data', (c) => (body += c));
      res.on('end', () => {
        let json: any;
        try { json = JSON.parse(body); } catch { /* not json */ }
        resolve({ status: res.statusCode ?? 0, headers: res.headers, body, json });
      });
    });
    req.on('error', reject);
    req.end();
  });
}

async function ready(port: number): Promise<void> {
  for (let i = 0; i < 50; i++) {
    try { await request(port, 'app.kurzhaar.localhost'); return; } catch { await new Promise((r) => setTimeout(r, 200)); }
  }
  throw new Error('the edge did not start');
}

let plain: { name: string; http: number; https: number };
let secure: { name: string; http: number; https: number };

before(async () => {
  docker(['network', 'create', NETWORK]);
  const name = `kz-edge-up-${suffix}`;
  docker(['run', '-d', '--name', name, '--network', NETWORK, '--network-alias', 'admin', '--network-alias', 'collector-upstream', '--network-alias', 'public-api-upstream', '--network-alias', 'dashboard-api-upstream', 'node:24-alpine', 'node', '-e', echo]);
  containers.push(name);
  plain = startEdge({});
  secure = startEdge({ KURZHAAR_TLS: 'internal', KURZHAAR_DOMAIN: 'kurzhaar.localhost' });
  await ready(plain.http);
  await ready(secure.http);
});

after(() => {
  for (const c of containers) { try { docker(['rm', '-f', c]); } catch { /* gone */ } }
  try { docker(['network', 'rm', NETWORK]); } catch { /* gone */ }
});

// verifies: REQ-WEB-8PST.S1 (each host reaches its app or backend and a reload inside an app shows the page)
// verifies: REQ-WEB-G7M4.S1 (six hosts, each to its service)
test('each of the six hosts reaches its own service', async () => {
  const app = await request(plain.http, 'app.kurzhaar.localhost');
  assert.equal(app.status, 200);
  assert.match(app.body, /<title>Kurzhaar<\/title>/);
  const reload = await request(plain.http, 'app.kurzhaar.localhost', '/sites/42/pages');
  assert.equal(reload.status, 200);
  assert.match(reload.body, /<title>Kurzhaar<\/title>/);

  const admin = await request(plain.http, 'admin.kurzhaar.localhost', '/users');
  assert.equal(admin.status, 200);
  assert.match(admin.body, /<title>Kurzhaar admin<\/title>/);

  const appApi = await request(plain.http, 'app-api.kurzhaar.localhost', '/dashboard/v1/sites', { cookie: 'kz_access=t' });
  assert.equal(appApi.json.port, 8091);
  assert.equal(appApi.json.url, '/dashboard/v1/sites');
  // The dashboard backend is the one that checks the cookie, so it must arrive.
  assert.equal(appApi.json.headers.cookie, 'kz_access=t');

  const adminApi = await request(plain.http, 'admin-api.kurzhaar.localhost', '/admin/v1/me');
  assert.equal(adminApi.json.port, 8090);
  assert.equal(adminApi.json.url, '/admin/v1/me');

  const collect = await request(plain.http, 'collect.kurzhaar.localhost', '/v1/collect', {}, 'POST');
  assert.equal(collect.json.port, 8080);
  assert.equal(collect.json.method, 'POST');

  const api = await request(plain.http, 'api.kurzhaar.localhost', '/v1/sites');
  assert.equal(api.json.port, 8081);
});

// verifies: REQ-WEB-G7M4.S3 (the collector and the public API receive no Cookie header)
test('the session cookie never reaches the collector or the public API', async () => {
  const cookie = { cookie: 'kz_access=secret-token' };
  const collect = await request(plain.http, 'collect.kurzhaar.localhost', '/', cookie);
  assert.equal(collect.json.headers.cookie, undefined);
  const api = await request(plain.http, 'api.kurzhaar.localhost', '/', cookie);
  assert.equal(api.json.headers.cookie, undefined);
  // The admin API needs the cookie, so it must keep it.
  const adminApi = await request(plain.http, 'admin-api.kurzhaar.localhost', '/', cookie);
  assert.equal(adminApi.json.headers.cookie, 'kz_access=secret-token');
});

// verifies: REQ-WEB-G7M4.S4 (the real client address reaches the collector in X-Forwarded-For, and a forged value is not kept)
test('the collector gets the real client address and not a forged one', async () => {
  const collect = await request(plain.http, 'collect.kurzhaar.localhost', '/', { 'x-forwarded-for': '203.0.113.9' });
  const forwarded: string = collect.json.headers['x-forwarded-for'];
  assert.ok(forwarded, 'X-Forwarded-For is set');
  assert.ok(!forwarded.includes('203.0.113.9'), forwarded);
});

// verifies: REQ-WEB-8PST.S2 (the exact origins of the two web apps are answered with credentials, every other origin gets nothing)
test('the API hosts answer CORS only for the two web apps', async () => {
  for (const origin of ['http://app.kurzhaar.localhost', 'http://admin.kurzhaar.localhost']) {
    for (const host of ['admin-api.kurzhaar.localhost', 'app-api.kurzhaar.localhost']) {
      const r = await request(plain.http, host, '/', { origin });
      assert.equal(r.headers['access-control-allow-origin'], origin);
      assert.equal(r.headers['access-control-allow-credentials'], 'true');
      assert.match(String(r.headers.vary), /Origin/);
      const pre = await request(plain.http, host, '/', { origin, 'access-control-request-method': 'POST' }, 'OPTIONS');
      assert.equal(pre.status, 204);
      assert.match(String(pre.headers['access-control-allow-headers']), /x-kurzhaar-csrf/);
    }
  }
  for (const origin of ['http://evil.example', 'http://collect.kurzhaar.localhost', 'http://app.kurzhaar.localhost.evil.example', 'null']) {
    const r = await request(plain.http, 'admin-api.kurzhaar.localhost', '/', { origin });
    assert.equal(r.headers['access-control-allow-origin'], undefined, origin);
    const pre = await request(plain.http, 'admin-api.kurzhaar.localhost', '/', { origin }, 'OPTIONS');
    assert.equal(pre.headers['access-control-allow-origin'], undefined, origin);
  }
});

// verifies: REQ-WEB-G7M4.S5 (a certificate is served for each host; the local authority stands in for Let's Encrypt)
test('the internal TLS mode serves a certificate for every host and redirects http', async () => {
  for (const host of ['app', 'app-api', 'admin', 'admin-api', 'collect', 'api']) {
    const name = `${host}.kurzhaar.localhost`;
    const cert = await new Promise<any>((resolve, reject) => {
      const req = https.request({ host: '127.0.0.1', port: secure.https, path: '/', servername: name, headers: { host: name }, rejectUnauthorized: false }, (res) => {
        resolve((res.socket as any).getPeerCertificate());
        res.resume();
      });
      req.on('error', reject);
      req.end();
    });
    assert.match(cert.subject.CN ?? cert.subjectaltname, new RegExp(name.replace(/\./g, '\\.')), name);
  }
  const redirect = await request(secure.http, 'app.kurzhaar.localhost', '/x');
  assert.equal(redirect.status, 308);
  assert.equal(redirect.headers.location, 'https://app.kurzhaar.localhost/x');
  const cors = await request(secure.https, 'admin-api.kurzhaar.localhost', '/', { origin: 'https://app.kurzhaar.localhost' }, 'GET', true);
  assert.equal(cors.headers['access-control-allow-origin'], 'https://app.kurzhaar.localhost');
});

// verifies: REQ-WEB-G7M4.S2 (the local default needs no domain and no port; a published port other than 80 is part of the allowed origin)
test('the defaults and a changed port are reflected in the allowed origins', async () => {
  const moved = startEdge({ KURZHAAR_HTTP_PORT: '8000', KURZHAAR_DOMAIN: 'dev.example.test' });
  for (let i = 0; i < 50; i++) { try { await request(moved.http, 'app.dev.example.test'); break; } catch { await new Promise((r) => setTimeout(r, 200)); } }
  const r = await request(moved.http, 'admin-api.dev.example.test', '/', { origin: 'http://app.dev.example.test:8000' });
  assert.equal(r.headers['access-control-allow-origin'], 'http://app.dev.example.test:8000');
  const plainOrigin = await request(moved.http, 'admin-api.dev.example.test', '/', { origin: 'http://app.dev.example.test' });
  assert.equal(plainOrigin.headers['access-control-allow-origin'], undefined);
});

test('settings that cannot work are refused with exit code 2', () => {
  const refuse = (env: Record<string, string>) => {
    try {
      docker(['run', '--rm', ...Object.entries(env).flatMap(([k, v]) => ['-e', `${k}=${v}`]), IMAGE, 'validate']);
    } catch (e: any) {
      assert.equal(e.status, 2, JSON.stringify(env));
      return;
    }
    assert.fail(`accepted ${JSON.stringify(env)}`);
  };
  refuse({ KURZHAAR_TLS: 'acme' });
  refuse({ KURZHAAR_TLS: 'acme', KURZHAAR_DOMAIN: 'example.org', KURZHAAR_HTTP_PORT: '8000' });
  refuse({ KURZHAAR_TLS: 'sometimes' });
  refuse({ KURZHAAR_DOMAIN: 'bad domain {' });
  refuse({ KURZHAAR_DOMAIN: 'Example.org' });
  refuse({ KURZHAAR_HTTP_PORT: 'eighty' });
});
