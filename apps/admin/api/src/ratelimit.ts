// spec: REQ-ADMIN-PFAE
// Failed sign-ins per key in a sliding window, in memory. Each replica counts on its own.

const MAX_KEYS = 100_000;

export class FailureLimiter {
  readonly #failures = new Map<string, number[]>();

  constructor(
    private readonly limit: number,
    private readonly windowMs: number,
    private readonly clock: () => number,
  ) {}

  #recent(key: string): number[] {
    const since = this.clock() - this.windowMs;
    const list = (this.#failures.get(key) ?? []).filter((t) => t > since);
    if (list.length) this.#failures.set(key, list);
    else this.#failures.delete(key);
    return list;
  }

  blocked(key: string): boolean {
    return this.#recent(key).length >= this.limit;
  }

  fail(key: string): void {
    const list = this.#recent(key);
    list.push(this.clock());
    this.#failures.set(key, list);
    // Bound memory under a flood of distinct keys: forget the oldest key.
    if (this.#failures.size > MAX_KEYS) {
      const oldest = this.#failures.keys().next().value;
      if (oldest !== undefined) this.#failures.delete(oldest);
    }
  }

  reset(key: string): void {
    this.#failures.delete(key);
  }
}
