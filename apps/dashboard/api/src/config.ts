// spec: REQ-DASHBOARD-XPJ4
// Secrets come from the environment only and never appear in a string form of the configuration.
import { createPublicKey, type KeyObject } from 'node:crypto';

/** A value that prints as a mask. Read it with `expose()`. */
export class Secret {
  readonly #value: string;
  constructor(value: string) {
    this.#value = value;
  }
  expose(): string {
    return this.#value;
  }
  toString(): string {
    return '***';
  }
  toJSON(): string {
    return '***';
  }
  [Symbol.for('nodejs.util.inspect.custom')](): string {
    return 'Secret(***)';
  }
}

export class ConfigError extends Error {}

/** Reads a required variable; the message names the variable, never its value. */
export function required(env: NodeJS.ProcessEnv, name: string): Secret {
  const v = env[name];
  if (!v) throw new ConfigError(`${name} is not set`);
  return new Secret(v);
}

export interface Listen {
  host: string;
  port: number;
}

/** `host:port`; the host may be an IPv6 address in brackets. */
export function parseListen(name: string, value: string): Listen {
  const m = /^(\[[^\]]+\]|[^:]+):(\d{1,5})$/.exec(value);
  const port = m ? Number(m[2]) : NaN;
  if (!m || port > 65535) throw new ConfigError(`${name} must be host:port, got ${JSON.stringify(value)}`);
  return { host: m[1]!.replace(/^\[|\]$/g, ''), port };
}

/** The raw 32-byte Ed25519 public key as 64 hex characters, as `kurzhaar-admin session-public-key` prints it. */
export function publicKeyFromHex(name: string, hex: string): KeyObject {
  if (!/^[0-9a-fA-F]{64}$/.test(hex)) throw new ConfigError(`${name} must be 64 hex characters (kurzhaar-admin session-public-key)`);
  const der = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), Buffer.from(hex, 'hex')]);
  return createPublicKey({ key: der, format: 'der', type: 'spki' });
}

export interface DashboardConfig {
  listen: Listen;
  /** A login in the Postgres role `kurzhaar_dashboard`: it reads the view `service_sites` only. */
  postgresUrl: Secret;
  clickhouse: {
    url: Secret;
    user: string | undefined;
    password: Secret | undefined;
    database: string;
  };
  /** Verifies the admin backend's access tokens; it cannot create one. */
  sessionPublicKey: KeyObject;
}

export function loadConfig(env: NodeJS.ProcessEnv = process.env): DashboardConfig {
  const database = env.KURZHAAR_DASHBOARD_CLICKHOUSE_DATABASE ?? 'kurzhaar_dashboard';
  if (!/^[A-Za-z_][A-Za-z0-9_]{0,63}$/.test(database)) throw new ConfigError('KURZHAAR_DASHBOARD_CLICKHOUSE_DATABASE is not a database name');
  const password = env.KURZHAAR_DASHBOARD_CLICKHOUSE_PASSWORD;
  return {
    listen: parseListen('KURZHAAR_DASHBOARD_LISTEN', env.KURZHAAR_DASHBOARD_LISTEN ?? '0.0.0.0:8091'),
    postgresUrl: required(env, 'KURZHAAR_DASHBOARD_POSTGRES_URL'),
    clickhouse: {
      url: required(env, 'KURZHAAR_DASHBOARD_CLICKHOUSE_URL'),
      user: env.KURZHAAR_DASHBOARD_CLICKHOUSE_USER || undefined,
      password: password ? new Secret(password) : undefined,
      database,
    },
    sessionPublicKey: publicKeyFromHex(
      'KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY',
      required(env, 'KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY').expose(),
    ),
  };
}
