import type { Role } from '@kurzhaar/web-shared/session';

export interface SiteKey {
  key: string;
  createdAt: string;
  revokedAt: string | null;
}

export interface Site {
  id: string;
  name: string;
  timezone: string;
  enabled: boolean;
  createdAt: string;
  keys?: SiteKey[];
}

export type Scope = 'read:stats' | 'read:events' | 'stream:read';
export const SCOPES: Scope[] = ['read:stats', 'read:events', 'stream:read'];

export interface ApiKey {
  id: string;
  prefix: string;
  name: string;
  scopes: Scope[];
  siteIds: string[];
  createdAt: string;
  expiresAt: string | null;
  revokedAt: string | null;
}

export interface CreatedApiKey extends ApiKey {
  key: string;
}

export interface User {
  id: string;
  email: string;
  role: Role;
  disabled: boolean;
}
