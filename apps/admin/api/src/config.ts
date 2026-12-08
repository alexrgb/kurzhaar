// spec: REQ-ADMIN-KB5M
// Secrets come from the environment only and never appear in a string form of the configuration.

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
