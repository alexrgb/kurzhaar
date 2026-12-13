// spec: REQ-WEB-GM5B
// What a role is offered (REQ-WEB-GM5B.S3). The backend checks the same rule again.
import type { Role } from '@kurzhaar/web-shared/session';

export type Section = 'sites' | 'api-keys' | 'users';

export function sectionsFor(role: Role): Section[] {
  if (role === 'owner') return ['sites', 'api-keys', 'users'];
  if (role === 'admin') return ['sites', 'api-keys'];
  return [];
}

/** A key's state in words. */
export function keyState(k: { revokedAt: string | null; expiresAt?: string | null }, nowMs: number): 'revoked' | 'expired' | 'active' {
  if (k.revokedAt) return 'revoked';
  if (k.expiresAt && Date.parse(k.expiresAt) <= nowMs) return 'expired';
  return 'active';
}

/** The `datetime-local` text the user typed, as a UTC ISO time; undefined when empty; null when not a time or not in the future. */
export function parseExpiry(text: string, nowMs: number): string | undefined | null {
  if (text.trim() === '') return undefined;
  const ms = Date.parse(`${text.trim()}Z`);
  if (Number.isNaN(ms) || ms <= nowMs) return null;
  return new Date(ms).toISOString();
}

/** Time zones the browser knows, for the site form. */
export function timeZones(): string[] {
  const list = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf?.('timeZone') ?? [];
  return ['UTC', ...list.filter((z) => z !== 'UTC')];
}
