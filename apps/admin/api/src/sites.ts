// spec: REQ-ADMIN-A5AQ, REQ-ADMIN-X930, REQ-ADMIN-AQKQ, REQ-ADMIN-8YFB
// Sites and their public keys. Changes reach the collector through the views and the
// notification triggers of the schema (ADR-DW71, REQ-ADMIN-M6W0).
import { randomBytes } from 'node:crypto';
import { Body, Controller, Delete, Get, HttpCode, HttpException, Inject, Param, Patch, Post, Req } from '@nestjs/common';
import { ApiBody, ApiCookieAuth, ApiCreatedResponse, ApiHeader, ApiNoContentResponse, ApiOkResponse, ApiResponse, ApiTags } from '@nestjs/swagger';
import type { Request } from 'express';
import { ERROR, NEW_SITE, SITE, SITE_CHANGE, SITE_KEY } from './schemas.ts';
import type pg from 'pg';
import { AtLeast, POOL, type User } from './auth.ts';
import { audit, inTransaction } from './db.ts';

type AuthedRequest = Request & { user?: User };

export interface SiteKey {
  key: string;
  createdAt: Date;
  revokedAt: Date | null;
}

export interface Site {
  id: string;
  name: string;
  timezone: string;
  enabled: boolean;
  createdAt: Date;
  keys?: SiteKey[];
}

const ID_ALPHABET = 'abcdefghijklmnopqrstuvwxyz0123456789';

/** 12 random lowercase letters and digits; never changes once given (ADR-S32J derives from it). */
export function newSiteId(): string {
  const bytes = randomBytes(12);
  // 256 is a multiple of 4 but not of 36; the bias of `% 36` over 12 characters is harmless for an id.
  return [...bytes].map((b) => ID_ALPHABET[b % ID_ALPHABET.length]).join('');
}

/** 24 URL-safe random characters (144 bits). */
export function newSiteKey(): string {
  return randomBytes(18).toString('base64url');
}

export function isTimeZone(tz: string): boolean {
  if (!/^[A-Za-z_]+(\/[A-Za-z0-9_+-]+)*$/.test(tz)) return false;
  try {
    new Intl.DateTimeFormat('en', { timeZone: tz });
    return true;
  } catch {
    return false;
  }
}

const badRequest = (message: string) => new HttpException({ statusCode: 400, message }, 400);
const notFound = () => new HttpException({ statusCode: 404, message: 'no such site' }, 404);

function name(v: unknown): string {
  if (typeof v !== 'string' || v.trim().length === 0 || v.length > 200) throw badRequest('name must be 1 to 200 characters');
  return v.trim();
}

function timezone(v: unknown): string {
  if (typeof v !== 'string' || !isTimeZone(v)) throw badRequest('timezone must be an IANA time zone name, such as Europe/Kyiv');
  return v;
}

const SITE_COLUMNS = 'id, name, timezone, enabled, created_at AS "createdAt"';

@Controller('admin/v1/sites')
@ApiTags('sites')
@ApiCookieAuth('session')
@ApiResponse({ status: 401, schema: ERROR, description: 'Not signed in' })
export class SitesController {
  constructor(@Inject(POOL) private readonly pool: pg.Pool) {}

  private async keys(c: pg.Pool | pg.ClientBase, id: string): Promise<SiteKey[]> {
    const { rows } = await c.query<SiteKey>(
      'SELECT key, created_at AS "createdAt", revoked_at AS "revokedAt" FROM site_keys WHERE site_id = $1 ORDER BY created_at, key',
      [id],
    );
    return rows;
  }

  /** The site, locked for the rest of the transaction; 404 when missing or deleted. */
  private async locked(c: pg.ClientBase, id: string): Promise<Site> {
    const { rows } = await c.query<Site>(`SELECT ${SITE_COLUMNS} FROM sites WHERE id = $1 AND deleted_at IS NULL FOR UPDATE`, [id]);
    if (!rows[0]) throw notFound();
    return rows[0];
  }

  @Get()
  @AtLeast('admin')
  @ApiOkResponse({ schema: { type: 'array', items: SITE } })
  async list(): Promise<Site[]> {
    const { rows } = await this.pool.query<Site>(`SELECT ${SITE_COLUMNS} FROM sites WHERE deleted_at IS NULL ORDER BY created_at, id`);
    return rows;
  }

  @Get(':id')
  @AtLeast('admin')
  @ApiOkResponse({ schema: SITE })
  @ApiResponse({ status: 404, schema: ERROR })
  async get(@Param('id') id: string): Promise<Site> {
    const { rows } = await this.pool.query<Site>(`SELECT ${SITE_COLUMNS} FROM sites WHERE id = $1 AND deleted_at IS NULL`, [id]);
    if (!rows[0]) throw notFound();
    return { ...rows[0], keys: await this.keys(this.pool, id) };
  }

  // spec: REQ-ADMIN-A5AQ
  @Post()
  @AtLeast('admin')
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: NEW_SITE })
  @ApiCreatedResponse({ schema: SITE })
  @ApiResponse({ status: 400, schema: ERROR })
  async create(@Body() body: unknown, @Req() req: AuthedRequest): Promise<Site> {
    const b = (body ?? {}) as Record<string, unknown>;
    if ('id' in b) throw badRequest('the site id is generated and cannot be chosen');
    const n = name(b.name);
    const tz = b.timezone === undefined ? 'UTC' : timezone(b.timezone);
    return inTransaction(this.pool, async (c) => {
      const id = newSiteId();
      const { rows } = await c.query<Site>(`INSERT INTO sites (id, name, timezone) VALUES ($1, $2, $3) RETURNING ${SITE_COLUMNS}`, [id, n, tz]);
      const key = newSiteKey();
      await c.query('INSERT INTO site_keys (key, site_id) VALUES ($1, $2)', [key, id]);
      await audit(c, { actor: req.user!.id, action: 'site.create', target: id, details: { name: n, timezone: tz } });
      await audit(c, { actor: req.user!.id, action: 'site_key.create', target: id, details: { key } });
      return { ...rows[0]!, keys: await this.keys(c, id) };
    });
  }

  // spec: REQ-ADMIN-A5AQ
  @Patch(':id')
  @AtLeast('admin')
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: SITE_CHANGE })
  @ApiOkResponse({ schema: SITE })
  @ApiResponse({ status: 404, schema: ERROR })
  async update(@Param('id') id: string, @Body() body: unknown, @Req() req: AuthedRequest): Promise<Site> {
    const b = (body ?? {}) as Record<string, unknown>;
    if ('id' in b) throw badRequest('the site id cannot change');
    const changes: Record<string, unknown> = {};
    if (b.name !== undefined) changes.name = name(b.name);
    if (b.timezone !== undefined) changes.timezone = timezone(b.timezone);
    if (b.enabled !== undefined) {
      if (typeof b.enabled !== 'boolean') throw badRequest('enabled must be a boolean');
      changes.enabled = b.enabled;
    }
    return inTransaction(this.pool, async (c) => {
      await this.locked(c, id);
      const { rows } = await c.query<Site>(
        `UPDATE sites SET name = COALESCE($2, name), timezone = COALESCE($3, timezone), enabled = COALESCE($4, enabled)
         WHERE id = $1 RETURNING ${SITE_COLUMNS}`,
        [id, changes.name ?? null, changes.timezone ?? null, changes.enabled ?? null],
      );
      const action = changes.enabled === false ? 'site.disable' : changes.enabled === true ? 'site.enable' : 'site.update';
      await audit(c, { actor: req.user!.id, action, target: id, details: changes });
      return rows[0]!;
    });
  }

  // spec: REQ-ADMIN-A5AQ
  /** Hides the site and its keys for good. Its events are not touched. */
  @Delete(':id')
  @AtLeast('admin')
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiNoContentResponse({ description: 'Deleted; events are kept' })
  async remove(@Param('id') id: string, @Req() req: AuthedRequest): Promise<void> {
    await inTransaction(this.pool, async (c) => {
      await this.locked(c, id);
      await c.query('UPDATE sites SET deleted_at = now() WHERE id = $1', [id]);
      await audit(c, { actor: req.user!.id, action: 'site.delete', target: id });
    });
  }

  // spec: REQ-ADMIN-X930
  @Post(':id/keys')
  @AtLeast('admin')
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiCreatedResponse({ schema: SITE_KEY })
  async addKey(@Param('id') id: string, @Req() req: AuthedRequest): Promise<SiteKey> {
    return inTransaction(this.pool, async (c) => {
      await this.locked(c, id);
      const { rows } = await c.query<SiteKey>(
        'INSERT INTO site_keys (key, site_id) VALUES ($1, $2) RETURNING key, created_at AS "createdAt", revoked_at AS "revokedAt"',
        [newSiteKey(), id],
      );
      await audit(c, { actor: req.user!.id, action: 'site_key.create', target: id, details: { key: rows[0]!.key } });
      return rows[0]!;
    });
  }

  // spec: REQ-ADMIN-X930
  /** Permanent: there is no call that brings a revoked key back. */
  @Delete(':id/keys/:key')
  @AtLeast('admin')
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiNoContentResponse({ description: 'Revoked for good' })
  async revokeKey(@Param('id') id: string, @Param('key') key: string, @Req() req: AuthedRequest): Promise<void> {
    await inTransaction(this.pool, async (c) => {
      await this.locked(c, id);
      const r = await c.query('UPDATE site_keys SET revoked_at = now() WHERE site_id = $1 AND key = $2 AND revoked_at IS NULL', [id, key]);
      if (!r.rowCount) throw new HttpException({ statusCode: 404, message: 'no such active key' }, 404);
      await audit(c, { actor: req.user!.id, action: 'site_key.revoke', target: id, details: { key } });
    });
  }
}
