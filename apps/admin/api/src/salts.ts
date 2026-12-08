// spec: REQ-ADMIN-2F2V, REQ-PRIVACY-E4TN
// Keeps the salts of the current and the next UTC day, and removes each salt ten minutes
// after its day: overwrite, delete, vacuum (ADR-D3BB, ADR-DW71, ADR-5F8M).
import { randomBytes } from 'node:crypto';
import type pg from 'pg';
import type { Metrics } from './metrics.ts';

const DAY_MS = 86_400_000;
/** A salt is removed once its day ended more than this long ago. */
export const SALT_GRACE_MS = 10 * 60_000;
/** Held while a run works, so replicas take turns. */
export const SALT_LOCK = 0x6b7a_736c; // "kzsl"

/** `YYYY-MM-DD` of the UTC day of `ms`. */
export function utcDay(ms: number): string {
  return new Date(Math.floor(ms / DAY_MS) * DAY_MS).toISOString().slice(0, 10);
}

export type RunResult = 'ok' | 'skipped';

export interface Logger {
  log(message: string): void;
  error(message: string): void;
}

export class SaltJobs {
  constructor(
    private readonly pool: pg.Pool,
    private readonly metrics: Metrics,
    private readonly log: Logger,
    private readonly clock: () => number = Date.now,
  ) {}

  /** One run of both jobs. Never throws: a failure is logged and counted. */
  async run(): Promise<RunResult | 'error'> {
    try {
      const r = await this.runOnce();
      this.metrics.saltRuns[r]++;
      return r;
    } catch (e) {
      this.metrics.saltRuns.error++;
      // Driver messages do not carry the connection string.
      this.log.error(`salt jobs failed: ${(e as Error).message}`);
      return 'error';
    }
  }

  private async runOnce(): Promise<RunResult> {
    const client = await this.pool.connect();
    try {
      const { rows } = await client.query<{ got: boolean }>('SELECT pg_try_advisory_lock($1) AS got', [SALT_LOCK]);
      if (!rows[0]?.got) return 'skipped';
      try {
        const now = this.clock();
        await this.create(client, now);
        await this.cleanUp(client, now);
        return 'ok';
      } finally {
        await client.query('SELECT pg_advisory_unlock($1)', [SALT_LOCK]);
      }
    } finally {
      client.release();
    }
  }

  private async create(client: pg.PoolClient, now: number): Promise<void> {
    for (const day of [utcDay(now), utcDay(now + DAY_MS)]) {
      const salt = randomBytes(32);
      try {
        const r = await client.query(
          'INSERT INTO session_salts (day, salt) VALUES ($1::date, $2) ON CONFLICT (day) DO NOTHING',
          [day, salt],
        );
        if (r.rowCount) {
          this.metrics.saltsCreated++;
          this.log.log(`created the salt of ${day}`);
        }
      } finally {
        salt.fill(0);
      }
    }
  }

  private async cleanUp(client: pg.PoolClient, now: number): Promise<void> {
    const before = utcDay(now - SALT_GRACE_MS);
    await client.query('BEGIN');
    let deleted = 0;
    try {
      // Overwrite first, so the old bytes are not what is left in the dead row version.
      await client.query('UPDATE session_salts SET salt = $2 WHERE day < $1::date', [before, Buffer.alloc(32)]);
      deleted = (await client.query('DELETE FROM session_salts WHERE day < $1::date', [before])).rowCount ?? 0;
      await client.query('COMMIT');
    } catch (e) {
      await client.query('ROLLBACK');
      throw e;
    }
    if (deleted > 0) {
      // VACUUM cannot run inside a transaction block.
      await client.query('VACUUM session_salts');
      this.metrics.saltsDeleted += deleted;
      this.log.log(`deleted ${deleted} salt(s) of days before ${before}`);
    }
  }
}
