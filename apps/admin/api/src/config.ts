// spec: REQ-ADMIN-KB5M
// Secrets come from the environment only and never appear in a string form of the configuration.
import { SessionKey } from './tokens.ts';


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

/** The URL with its password replaced, for logs. */
export function maskUrl(url: string): string {
  try {
    const u = new URL(url);
    if (u.password) u.password = '***';
    return u.toString();
  } catch {
    return '***';
  }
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

export interface AdminConfig {
  /** Connection of the running service: a login in `kurzhaar_admin_app`. */
  databaseUrl: Secret;
  /** Health and, later, the admin API. */
  listen: Listen;
  /** Prometheus metrics; not meant to be published. */
  metricsListen: Listen;
  /** Signs session tokens (Ed25519 seed). */
  sessionKey: SessionKey;
  /** Domain of the shared access cookie, such as `.example.org`; unset for a host-only cookie. */
  cookieDomain: string | undefined;
  /** How often the salt jobs run, in milliseconds. */
  saltIntervalMs: number;
}

/** A domain such as `.kurzhaar.localhost`: lowercase labels, nothing that could end the cookie header. */
function cookieDomain(value: string | undefined): string | undefined {
  if (!value) return undefined;
  if (!/^\.?[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$/.test(value)) {
    throw new ConfigError('KURZHAAR_ADMIN_COOKIE_DOMAIN must be a lowercase domain such as .example.org');
  }
  return value;
}

export function loadConfig(env: NodeJS.ProcessEnv = process.env): AdminConfig {
  return {
    databaseUrl: required(env, 'KURZHAAR_ADMIN_DATABASE_URL'),
    listen: parseListen('KURZHAAR_ADMIN_LISTEN', env.KURZHAAR_ADMIN_LISTEN ?? '0.0.0.0:8090'),
    metricsListen: parseListen('KURZHAAR_ADMIN_METRICS_LISTEN', env.KURZHAAR_ADMIN_METRICS_LISTEN ?? '0.0.0.0:9091'),
    sessionKey: SessionKey.fromHex('KURZHAAR_ADMIN_SESSION_KEY', required(env, 'KURZHAAR_ADMIN_SESSION_KEY').expose()),
    cookieDomain: cookieDomain(env.KURZHAAR_ADMIN_COOKIE_DOMAIN),
    saltIntervalMs: 60_000,
  };
}
