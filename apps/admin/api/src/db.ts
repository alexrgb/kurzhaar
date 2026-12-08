import type pg from 'pg';

/** Runs `f` in a transaction on one client of the pool. */
export async function inTransaction<T>(pool: pg.Pool, f: (c: pg.PoolClient) => Promise<T>): Promise<T> {
  const c = await pool.connect();
  try {
    await c.query('BEGIN');
    const r = await f(c);
    await c.query('COMMIT');
    return r;
  } catch (e) {
    await c.query('ROLLBACK').catch(() => undefined);
    throw e;
  } finally {
    c.release();
  }
}

export interface AuditEntry {
  actor: string;
  action: string;
  target?: string;
  details?: Record<string, unknown>;
}

// spec: REQ-ADMIN-8YFB
/** Written in the caller's transaction, so a change and its entry commit or roll back together. Never pass a secret in `details`. */
export async function audit(c: pg.ClientBase, e: AuditEntry): Promise<void> {
  await c.query('INSERT INTO audit_log (actor, action, target, details) VALUES ($1, $2, $3, $4)', [
    e.actor,
    e.action,
    e.target ?? '',
    JSON.stringify(e.details ?? {}),
  ]);
}
