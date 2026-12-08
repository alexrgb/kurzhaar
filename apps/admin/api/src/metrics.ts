// Counters in the Prometheus text format, served on their own listener.
import { createServer, type Server } from 'node:http';
import type { Listen } from './config.ts';

export class Metrics {
  saltRuns = { ok: 0, skipped: 0, error: 0 };
  saltsCreated = 0;
  saltsDeleted = 0;

  render(): string {
    return [
      '# HELP kurzhaar_admin_salt_job_runs_total Runs of the salt jobs by result; skipped means another replica held the lock.',
      '# TYPE kurzhaar_admin_salt_job_runs_total counter',
      ...Object.entries(this.saltRuns).map(([r, n]) => `kurzhaar_admin_salt_job_runs_total{result="${r}"} ${n}`),
      '# HELP kurzhaar_admin_salts_created_total Daily salts created.',
      '# TYPE kurzhaar_admin_salts_created_total counter',
      `kurzhaar_admin_salts_created_total ${this.saltsCreated}`,
      '# HELP kurzhaar_admin_salts_deleted_total Daily salts overwritten and deleted after their day.',
      '# TYPE kurzhaar_admin_salts_deleted_total counter',
      `kurzhaar_admin_salts_deleted_total ${this.saltsDeleted}`,
      '',
    ].join('\n');
  }

  async serve(at: Listen): Promise<Server> {
    const server = createServer((req, res) => {
      if (req.method === 'GET' && req.url === '/metrics') {
        res.writeHead(200, { 'content-type': 'text/plain; version=0.0.4' }).end(this.render());
      } else {
        res.writeHead(404).end();
      }
    });
    await new Promise<void>((resolve, reject) => server.once('error', reject).listen(at.port, at.host, resolve));
    return server;
  }
}
