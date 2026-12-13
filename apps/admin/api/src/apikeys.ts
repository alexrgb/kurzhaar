// spec: REQ-ADMIN-NP2N, REQ-AUTH-SBHM, REQ-AUTH-B798, REQ-AUTH-ZDDT
// API keys for the public API, the MCP server and the stream (ADR-0GM5, ADR-5F8M). The full key
// is returned once; Postgres keeps its prefix and SHA-256. The format is fixed by the shared
// vectors in contracts/api-keys, which crates/auth runs too.
import { createHash, randomBytes } from 'node:crypto';
import { Body, Controller, Delete, Get, HttpCode, HttpException, Inject, Param, Post, Req } from '@nestjs/common';
import { ApiBody, ApiCookieAuth, ApiCreatedResponse, ApiHeader, ApiNoContentResponse, ApiOkResponse, ApiResponse, ApiTags } from '@nestjs/swagger';
import type { Request } from 'express';
import { API_KEY, API_KEY_REQUEST, ERROR, NEW_API_KEY } from './schemas.ts';
import type pg from 'pg';
import { AtLeast, CLOCK, POOL, type User } from './auth.ts';
import { audit, inTransaction } from './db.ts';

export const KEY_PREFIX = 'kz_live_';
export const RANDOM_LEN = 32;
export const PREFIX_LEN = 12;
export const SCOPES = ['read:stats', 'read:events', 'stream:read'] as const;

const BASE62 = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';

/** A new key: 32 base62 characters, drawn without bias (bytes of 248 and above are skipped). */
export function newApiKey(): string {
  let out = KEY_PREFIX;
  while (out.length < KEY_PREFIX.length + RANDOM_LEN) {
    for (const b of randomBytes(48)) {
      if (b < 248 && out.length < KEY_PREFIX.length + RANDOM_LEN) out += BASE62[b % 62];
    }
  }
  return out;
}

export function isWellFormed(key: string): boolean {
  return new RegExp(`^${KEY_PREFIX}[0-9A-Za-z]{${RANDOM_LEN}}$`).test(key);
}

export function prefixOf(key: string): string {
  return key.slice(0, PREFIX_LEN);
}

export function hashOf(key: string): string {
  return createHash('sha256').update(key).digest('hex');
}

type AuthedRequest = Request & { user?: User };

export interface ApiKey {
  id: string;
  prefix: string;
  name: string;
  scopes: string[];
  siteIds: string[];
  createdAt: Date;
  expiresAt: Date | null;
  revokedAt: Date | null;
}

const COLUMNS =
  'id, prefix, name, scopes, site_ids AS "siteIds", created_at AS "createdAt", expires_at AS "expiresAt", revoked_at AS "revokedAt"';

const badRequest = (message: string) => new HttpException({ statusCode: 400, message }, 400);

@Controller('admin/v1/api-keys')
@ApiTags('api-keys')
@ApiCookieAuth('session')
@ApiResponse({ status: 401, schema: ERROR, description: 'Not signed in' })
export class ApiKeysController {
  constructor(
    @Inject(POOL) private readonly pool: pg.Pool,
    @Inject(CLOCK) private readonly clock: () => number,
  ) {}

  // spec: REQ-AUTH-SBHM
  /** Lists show the prefix only; the key itself is never read back. */
  @Get()
  @AtLeast('admin')
  @ApiOkResponse({ schema: { type: 'array', items: API_KEY } })
  async list(): Promise<ApiKey[]> {
    const { rows } = await this.pool.query<ApiKey>(`SELECT ${COLUMNS} FROM api_keys ORDER BY created_at, id`);
    return rows;
  }

  // spec: REQ-ADMIN-NP2N, REQ-AUTH-SBHM
  @Post()
  @AtLeast('admin')
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: API_KEY_REQUEST })
  @ApiCreatedResponse({ schema: NEW_API_KEY })
  @ApiResponse({ status: 400, schema: ERROR })
  async create(@Body() body: unknown, @Req() req: AuthedRequest): Promise<ApiKey & { key: string }> {
    const b = (body ?? {}) as Record<string, unknown>;
    if (typeof b.name !== 'string' || b.name.trim().length === 0 || b.name.length > 200) throw badRequest('name must be 1 to 200 characters');
    const name = b.name.trim();
    const scopes = b.scopes;
    if (!Array.isArray(scopes) || scopes.length === 0 || scopes.some((s) => !(SCOPES as readonly unknown[]).includes(s))) {
      throw badRequest(`scopes must be a non-empty list of ${SCOPES.join(', ')}`);
    }
    const siteIds = b.siteIds ?? [];
    if (!Array.isArray(siteIds) || siteIds.some((s) => typeof s !== 'string')) throw badRequest('siteIds must be a list of site ids');
    let expiresAt: Date | null = null;
    if (b.expiresAt !== undefined && b.expiresAt !== null) {
      expiresAt = typeof b.expiresAt === 'string' ? new Date(b.expiresAt) : new Date(NaN);
      if (Number.isNaN(expiresAt.getTime()) || expiresAt.getTime() <= this.clock()) throw badRequest('expiresAt must be a time in the future');
    }
    return inTransaction(this.pool, async (c) => {
      const unique = [...new Set(siteIds as string[])];
      if (unique.length) {
        const { rows } = await c.query<{ id: string }>('SELECT id FROM sites WHERE id = ANY($1) AND deleted_at IS NULL', [unique]);
        const missing = unique.filter((s) => !rows.some((r) => r.id === s));
        if (missing.length) throw badRequest(`no such site: ${missing.join(', ')}`);
      }
      // Four random characters in the prefix can collide among many keys; draw again then.
      for (let attempt = 0; ; attempt++) {
        const key = newApiKey();
        await c.query('SAVEPOINT key');
        try {
          const { rows } = await c.query<ApiKey>(
            `INSERT INTO api_keys (prefix, hash, name, scopes, site_ids, created_by, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING ${COLUMNS}`,
            [prefixOf(key), hashOf(key), name, [...new Set(scopes as string[])], unique, req.user!.id, expiresAt],
          );
          const row = rows[0]!;
          await audit(c, {
            actor: req.user!.id,
            action: 'api_key.create',
            target: row.prefix,
            details: { name, scopes: row.scopes, siteIds: row.siteIds, expiresAt },
          });
          return { ...row, key };
        } catch (e) {
          if ((e as { constraint?: string }).constraint === 'api_keys_prefix_key' && attempt < 5) {
            await c.query('ROLLBACK TO SAVEPOINT key');
            continue;
          }
          throw e;
        }
      }
    });
  }

  // spec: REQ-AUTH-B798, REQ-AUTH-ZDDT
  /** Permanent: there is no call that brings a revoked key back. */
  @Delete(':id')
  @AtLeast('admin')
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiNoContentResponse({ description: 'Revoked for good' })
  @ApiResponse({ status: 404, schema: ERROR })
  async revoke(@Param('id') id: string, @Req() req: AuthedRequest): Promise<void> {
    if (!/^[0-9a-f-]{36}$/.test(id)) throw new HttpException({ statusCode: 404, message: 'no such active key' }, 404);
    await inTransaction(this.pool, async (c) => {
      const { rows } = await c.query<{ prefix: string }>(
        'UPDATE api_keys SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL RETURNING prefix',
        [id],
      );
      if (!rows[0]) throw new HttpException({ statusCode: 404, message: 'no such active key' }, 404);
      await audit(c, { actor: req.user!.id, action: 'api_key.revoke', target: rows[0].prefix });
    });
  }
}
