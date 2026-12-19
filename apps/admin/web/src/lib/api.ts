// spec: REQ-WEB-GM5B, REQ-WEB-4A00
import { Failed, type Role, type Session } from '@kurzhaar/web-shared/session';
import type { ApiKey, CreatedApiKey, Scope, Site, SiteKey, User } from './types.ts';

export { Unauthorized, Failed } from '@kurzhaar/web-shared/session';

export interface NewApiKey {
  name: string;
  scopes: Scope[];
  siteIds: string[];
  expiresAt?: string;
}

export interface Api {
  sites(): Promise<Site[]>;
  site(id: string): Promise<Site>;
  createSite(name: string, timezone: string): Promise<Site>;
  updateSite(id: string, change: { name?: string; timezone?: string; enabled?: boolean }): Promise<Site>;
  deleteSite(id: string): Promise<void>;
  addSiteKey(id: string): Promise<SiteKey>;
  revokeSiteKey(id: string, key: string): Promise<void>;
  apiKeys(): Promise<ApiKey[]>;
  createApiKey(input: NewApiKey): Promise<CreatedApiKey>;
  revokeApiKey(id: string): Promise<void>;
  users(): Promise<User[]>;
  createUser(email: string, role: Role, password: string): Promise<User>;
  updateUser(id: string, change: { role?: Role; disabled?: boolean }): Promise<User>;
  changePassword(currentPassword: string, newPassword: string): Promise<void>;
}

/** What the server said went wrong, in its own words when it gave a message. */
async function failure(res: Response): Promise<Failed> {
  let message = `The server answered ${res.status}.`;
  try {
    const body = (await res.json()) as { message?: string | string[] };
    const m = Array.isArray(body.message) ? body.message.join('; ') : body.message;
    if (m) message = m;
  } catch { /* no body */ }
  return new Failed(message, res.status);
}

export function createApi(adminApi: string, session: Pick<Session, 'call'>): Api {
  async function run(path: string, method: string, body?: unknown): Promise<Response> {
    const res = await session.call(`${adminApi}/admin/v1${path}`, { method, body });
    if (!res.ok) throw await failure(res);
    return res;
  }
  const json = async <T>(path: string, method = 'GET', body?: unknown): Promise<T> => (await run(path, method, body)).json() as Promise<T>;
  const e = encodeURIComponent;

  return {
    sites: () => json('/sites'),
    site: (id) => json(`/sites/${e(id)}`),
    createSite: (name, timezone) => json('/sites', 'POST', { name, timezone }),
    updateSite: (id, change) => json(`/sites/${e(id)}`, 'PATCH', change),
    deleteSite: async (id) => void (await run(`/sites/${e(id)}`, 'DELETE')),
    addSiteKey: (id) => json(`/sites/${e(id)}/keys`, 'POST'),
    revokeSiteKey: async (id, key) => void (await run(`/sites/${e(id)}/keys/${e(key)}`, 'DELETE')),
    apiKeys: () => json('/api-keys'),
    createApiKey: (input) => json('/api-keys', 'POST', input),
    revokeApiKey: async (id) => void (await run(`/api-keys/${e(id)}`, 'DELETE')),
    users: () => json('/users'),
    createUser: (email, role, password) => json('/users', 'POST', { email, role, password }),
    updateUser: (id, change) => json(`/users/${e(id)}`, 'PATCH', change),
    changePassword: async (currentPassword, newPassword) => void (await run('/me/password', 'POST', { currentPassword, newPassword })),
  };
}
