// spec: REQ-ADMIN-ZSQR, REQ-ADMIN-PFAE, REQ-ADMIN-AQKQ, REQ-ADMIN-8YFB, REQ-ADMIN-73C6
// Sign-in, sessions, the guards every request passes, and user management (ADR-5F8M).
import {
  Body,
  Controller,
  Get,
  HttpCode,
  HttpException,
  Inject,
  Injectable,
  Param,
  Patch,
  Post,
  Req,
  Res,
  SetMetadata,
  type CanActivate,
  type ExecutionContext,
} from '@nestjs/common';
import { Reflector } from '@nestjs/core';
import { ApiBody, ApiCookieAuth, ApiHeader, ApiNoContentResponse, ApiOkResponse, ApiCreatedResponse, ApiResponse, ApiTags } from '@nestjs/swagger';
import { ERROR, NEW_USER, PASSWORD_CHANGE, SIGN_IN, USER, USER_CHANGE, USER_ROW } from './schemas.ts';
import type { Request, Response } from 'express';
import type pg from 'pg';
import { audit, inTransaction } from './db.ts';
import { DUMMY_HASH, hashPassword, MIN_PASSWORD_LENGTH, verifyPassword } from './passwords.ts';
import { FailureLimiter } from './ratelimit.ts';
import { ACCESS_TTL_S, newRefreshToken, REFRESH_TTL_S, sha256hex, type SessionKey } from './tokens.ts';

export const POOL = Symbol('pg.Pool');
export const CLOCK = Symbol('Clock');
export const SESSION_KEY = Symbol('SessionKey');
/** The domain of the shared access cookie, or undefined for a host-only cookie. */
export const COOKIE_DOMAIN = Symbol('CookieDomain');

export const ROLES = ['viewer', 'admin', 'owner'] as const;
export type Role = (typeof ROLES)[number];
const RANK: Record<Role, number> = { viewer: 0, admin: 1, owner: 2 };

/** The header every request that changes state must carry; a cross-site form cannot set it. */
export const CSRF_HEADER = 'x-kurzhaar-csrf';
const ACCESS_COOKIE = 'kz_access';
const REFRESH_COOKIE = 'kz_refresh';
// The access cookie is shared by the dashboard and the admin, so it is valid on every path and,
// when KURZHAAR_ADMIN_COOKIE_DOMAIN is set, on every host of that domain (ADR-FW1N). The refresh
// cookie is for the admin API only: host-only, on its own path.
const ACCESS_PATH = '/';
const REFRESH_PATH = '/admin/v1/auth';

export interface User {
  id: string;
  email: string;
  role: Role;
}

type AuthedRequest = Request & { user?: User };

const PUBLIC = 'kurzhaar:public';
const MIN_ROLE = 'kurzhaar:role';
/** No session needed. */
export const Public = () => SetMetadata(PUBLIC, true);
/** At least this role. */
export const AtLeast = (role: Role) => SetMetadata(MIN_ROLE, role);

const unauthorized = () => new HttpException({ statusCode: 401, message: 'not signed in' }, 401);
const badRequest = (message: string) => new HttpException({ statusCode: 400, message }, 400);

function cookies(req: Request): Map<string, string> {
  const out = new Map<string, string>();
  for (const part of (req.headers.cookie ?? '').split(';')) {
    const i = part.indexOf('=');
    if (i > 0) out.set(part.slice(0, i).trim(), part.slice(i + 1).trim());
  }
  return out;
}

function cookie(name: string, value: string, path: string, maxAge: number, domain?: string): string {
  const scope = domain ? `; Domain=${domain}` : '';
  return `${name}=${value}; Path=${path}${scope}; Max-Age=${maxAge}; HttpOnly; Secure; SameSite=Strict`;
}

function str(body: unknown, key: string): string {
  const v = (body as Record<string, unknown> | undefined)?.[key];
  if (typeof v !== 'string') throw badRequest(`${key} must be a string`);
  return v;
}

/** Issues an access token and a new refresh session, in the caller's transaction. */
async function issueSession(
  c: pg.ClientBase,
  res: Response,
  user: Pick<User, 'id' | 'role'>,
  key: SessionKey,
  now: number,
  cookieDomain: string | undefined,
): Promise<void> {
  const refresh = newRefreshToken();
  await c.query('INSERT INTO refresh_sessions (user_id, token_hash, expires_at) VALUES ($1, $2, $3)', [
    user.id,
    sha256hex(refresh),
    new Date(now + REFRESH_TTL_S * 1000),
  ]);
  res.setHeader('Set-Cookie', [
    cookie(ACCESS_COOKIE, key.signAccess(user.id, user.role, Math.floor(now / 1000)), ACCESS_PATH, ACCESS_TTL_S, cookieDomain),
    cookie(REFRESH_COOKIE, refresh, REFRESH_PATH, REFRESH_TTL_S),
  ]);
}

// spec: REQ-ADMIN-ZSQR
/** Rejects a request that changes state without the CSRF header. */
@Injectable()
export class CsrfGuard implements CanActivate {
  canActivate(ctx: ExecutionContext): boolean {
    const req = ctx.switchToHttp().getRequest<Request>();
    if (['GET', 'HEAD', 'OPTIONS'].includes(req.method)) return true;
    if (req.headers[CSRF_HEADER] !== '1') throw new HttpException({ statusCode: 403, message: `missing ${CSRF_HEADER} header` }, 403);
    return true;
  }
}

// spec: REQ-ADMIN-AQKQ
/** Every route needs a valid access token of an enabled user unless marked public; then the role is checked. */
@Injectable()
export class AuthGuard implements CanActivate {
  constructor(
    @Inject(Reflector) private readonly reflector: Reflector,
    @Inject(POOL) private readonly pool: pg.Pool,
    @Inject(SESSION_KEY) private readonly key: SessionKey,
    @Inject(CLOCK) private readonly clock: () => number,
  ) {}

  async canActivate(ctx: ExecutionContext): Promise<boolean> {
    const targets = [ctx.getHandler(), ctx.getClass()];
    if (this.reflector.getAllAndOverride<boolean>(PUBLIC, targets)) return true;
    const req = ctx.switchToHttp().getRequest<AuthedRequest>();
    const token = cookies(req).get(ACCESS_COOKIE);
    const claims = token && this.key.verifyAccess(token, Math.floor(this.clock() / 1000));
    if (!claims) throw unauthorized();
    // The current role and state, so a change takes effect at once rather than at expiry.
    const { rows } = await this.pool.query<User>(
      'SELECT id, email, role FROM users WHERE id = $1 AND disabled_at IS NULL',
      [claims.sub],
    );
    const user = rows[0];
    if (!user) throw unauthorized();
    req.user = user;
    const min = this.reflector.getAllAndOverride<Role | undefined>(MIN_ROLE, targets) ?? 'viewer';
    if (RANK[user.role] < RANK[min]) throw new HttpException({ statusCode: 403, message: `needs the ${min} role` }, 403);
    return true;
  }
}

/** Sign-in failures: per client address and per account. */
@Injectable()
export class Limiters {
  readonly byAddress: FailureLimiter;
  readonly byAccount: FailureLimiter;
  constructor(@Inject(CLOCK) clock: () => number) {
    this.byAddress = new FailureLimiter(20, 15 * 60_000, clock);
    this.byAccount = new FailureLimiter(5, 15 * 60_000, clock);
  }
}

@Controller('admin/v1/auth')
@ApiTags('auth')
export class AuthController {
  constructor(
    @Inject(POOL) private readonly pool: pg.Pool,
    @Inject(SESSION_KEY) private readonly key: SessionKey,
    @Inject(CLOCK) private readonly clock: () => number,
    @Inject(Limiters) private readonly limiters: Limiters,
    @Inject(COOKIE_DOMAIN) private readonly cookieDomain: string | undefined,
  ) {}

  /** Issues an access token and a new refresh session, in the caller's transaction. */
  private issue(c: pg.ClientBase, res: Response, user: Pick<User, 'id' | 'role'>): Promise<void> {
    return issueSession(c, res, user, this.key, this.clock(), this.cookieDomain);
  }

  // spec: REQ-ADMIN-ZSQR, REQ-ADMIN-PFAE
  @Post('sign-in')
  @Public()
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: SIGN_IN })
  @ApiNoContentResponse({ description: 'Signed in; sets the kz_access and kz_refresh cookies' })
  @ApiResponse({ status: 401, schema: ERROR, description: 'Wrong e-mail or password' })
  @ApiResponse({ status: 429, schema: ERROR, description: 'Too many failed sign-ins' })
  async signIn(@Body() body: unknown, @Req() req: Request, @Res({ passthrough: true }) res: Response): Promise<void> {
    const email = str(body, 'email').trim().toLowerCase();
    const password = str(body, 'password');
    const address = req.socket.remoteAddress ?? 'unknown';
    if (this.limiters.byAddress.blocked(address) || this.limiters.byAccount.blocked(email)) {
      throw new HttpException({ statusCode: 429, message: 'too many failed sign-ins, try again later' }, 429);
    }
    const { rows } = await this.pool.query<User & { password_hash: string }>(
      'SELECT id, email, role, password_hash FROM users WHERE lower(email) = $1 AND disabled_at IS NULL',
      [email],
    );
    const user = rows[0];
    // Unknown accounts are verified against a dummy hash, so the answer takes the same time.
    const ok = await verifyPassword(password, user?.password_hash ?? DUMMY_HASH);
    if (!user || !ok) {
      this.limiters.byAddress.fail(address);
      this.limiters.byAccount.fail(email);
      throw new HttpException({ statusCode: 401, message: 'invalid e-mail or password' }, 401);
    }
    this.limiters.byAccount.reset(email);
    await inTransaction(this.pool, async (c) => {
      await this.issue(c, res, user);
      await audit(c, { actor: user.id, action: 'user.sign_in', target: user.id });
    });
  }

  // spec: REQ-ADMIN-ZSQR
  @Post('refresh')
  @Public()
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiNoContentResponse({ description: 'New kz_access and kz_refresh cookies' })
  @ApiResponse({ status: 401, schema: ERROR, description: 'Unknown, expired or reused refresh token' })
  async refresh(@Req() req: Request, @Res({ passthrough: true }) res: Response): Promise<void> {
    const token = cookies(req).get(REFRESH_COOKIE);
    if (!token) throw unauthorized();
    const outcome = await inTransaction(this.pool, async (c) => {
      const { rows } = await c.query<{ id: string; user_id: string; expired: boolean; revoked: boolean; role: Role | null }>(
        `SELECT s.id, s.user_id, s.expires_at <= $2 AS expired, s.revoked_at IS NOT NULL AS revoked,
                (SELECT role FROM users u WHERE u.id = s.user_id AND u.disabled_at IS NULL) AS role
         FROM refresh_sessions s WHERE s.token_hash = $1 FOR UPDATE`,
        [sha256hex(token), new Date(this.clock())],
      );
      const s = rows[0];
      if (!s) return 'unknown' as const;
      if (s.revoked) {
        // A used token came back: someone else may hold the chain. End every session of the user.
        await c.query('UPDATE refresh_sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL', [s.user_id]);
        await audit(c, { actor: s.user_id, action: 'session.reuse', target: s.user_id });
        return 'reused' as const;
      }
      if (s.expired || !s.role) return 'unknown' as const;
      await c.query('UPDATE refresh_sessions SET revoked_at = now() WHERE id = $1', [s.id]);
      await this.issue(c, res, { id: s.user_id, role: s.role });
      return 'ok' as const;
    });
    if (outcome !== 'ok') throw unauthorized();
  }

  @Post('sign-out')
  @Public()
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiNoContentResponse({ description: 'Session ended, cookies cleared' })
  async signOut(@Req() req: Request, @Res({ passthrough: true }) res: Response): Promise<void> {
    const token = cookies(req).get(REFRESH_COOKIE);
    if (token) {
      await inTransaction(this.pool, async (c) => {
        const { rows } = await c.query<{ user_id: string }>(
          'UPDATE refresh_sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL RETURNING user_id',
          [sha256hex(token)],
        );
        if (rows[0]) await audit(c, { actor: rows[0].user_id, action: 'user.sign_out', target: rows[0].user_id });
      });
    }
    res.setHeader('Set-Cookie', [cookie(ACCESS_COOKIE, '', ACCESS_PATH, 0, this.cookieDomain), cookie(REFRESH_COOKIE, '', REFRESH_PATH, 0)]);
  }
}

@Controller('admin/v1/me')
@ApiTags('auth')
@ApiCookieAuth('session')
export class MeController {
  constructor(
    @Inject(POOL) private readonly pool: pg.Pool,
    @Inject(SESSION_KEY) private readonly key: SessionKey,
    @Inject(CLOCK) private readonly clock: () => number,
    @Inject(Limiters) private readonly limiters: Limiters,
    @Inject(COOKIE_DOMAIN) private readonly cookieDomain: string | undefined,
  ) {}

  @Get()
  @ApiOkResponse({ schema: USER })
  me(@Req() req: AuthedRequest): User {
    return req.user!;
  }

  // spec: REQ-ADMIN-73C6
  @Post('password')
  @HttpCode(204)
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: PASSWORD_CHANGE })
  @ApiNoContentResponse({ description: 'Password changed; the other sessions of the user ended; new kz_access and kz_refresh cookies' })
  @ApiResponse({ status: 400, schema: ERROR, description: 'The new password is too short or equals the current one' })
  @ApiResponse({ status: 403, schema: ERROR, description: 'The current password is wrong' })
  @ApiResponse({ status: 429, schema: ERROR, description: 'Too many failed attempts' })
  async changePassword(@Body() body: unknown, @Req() req: AuthedRequest, @Res({ passthrough: true }) res: Response): Promise<void> {
    const current = str(body, 'currentPassword');
    const next = str(body, 'newPassword');
    const user = req.user!;
    const account = user.email.toLowerCase();
    // Same limit as sign-in: a stolen session must not be a way to guess the password.
    if (this.limiters.byAccount.blocked(account)) {
      throw new HttpException({ statusCode: 429, message: 'too many failed attempts, try again later' }, 429);
    }
    const { rows } = await this.pool.query<{ password_hash: string }>('SELECT password_hash FROM users WHERE id = $1', [user.id]);
    if (!(await verifyPassword(current, rows[0]?.password_hash ?? DUMMY_HASH))) {
      this.limiters.byAccount.fail(account);
      throw new HttpException({ statusCode: 403, message: 'the current password is wrong' }, 403);
    }
    if (next.length < MIN_PASSWORD_LENGTH) throw badRequest(`the new password must have at least ${MIN_PASSWORD_LENGTH} characters`);
    if (next === current) throw badRequest('the new password must differ from the current one');
    this.limiters.byAccount.reset(account);
    const hash = await hashPassword(next);
    await inTransaction(this.pool, async (c) => {
      await c.query('UPDATE users SET password_hash = $2 WHERE id = $1', [user.id, hash]);
      // Every session, this browser's included, ends; this browser gets a fresh one.
      await c.query('UPDATE refresh_sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL', [user.id]);
      await issueSession(c, res, user, this.key, this.clock(), this.cookieDomain);
      await audit(c, { actor: user.id, action: 'user.password_change', target: user.id });
    });
  }
}

function role(v: unknown): Role {
  if (typeof v !== 'string' || !(ROLES as readonly string[]).includes(v)) throw badRequest(`role must be one of ${ROLES.join(', ')}`);
  return v as Role;
}

export async function createUser(c: pg.ClientBase, actor: string, email: string, r: Role, password: string): Promise<User> {
  if (password.length < MIN_PASSWORD_LENGTH) throw badRequest(`the password must have at least ${MIN_PASSWORD_LENGTH} characters`);
  if (!/^[^@\s]+@[^@\s]+$/.test(email)) throw badRequest('email is not an e-mail address');
  try {
    const { rows } = await c.query<User>(
      'INSERT INTO users (email, password_hash, role) VALUES ($1, $2, $3) RETURNING id, email, role',
      [email, await hashPassword(password), r],
    );
    const user = rows[0]!;
    await audit(c, { actor, action: 'user.create', target: user.id, details: { email, role: r } });
    return user;
  } catch (e) {
    if ((e as { code?: string }).code === '23505') throw new HttpException({ statusCode: 409, message: 'a user with this e-mail exists' }, 409);
    throw e;
  }
}

// spec: REQ-ADMIN-AQKQ
@Controller('admin/v1/users')
@AtLeast('owner')
@ApiTags('users')
@ApiCookieAuth('session')
@ApiResponse({ status: 403, schema: ERROR, description: 'Needs the owner role' })
export class UsersController {
  constructor(@Inject(POOL) private readonly pool: pg.Pool) {}

  @Get()
  @ApiOkResponse({ schema: { type: 'array', items: USER_ROW } })
  async list(): Promise<(User & { disabled: boolean })[]> {
    const { rows } = await this.pool.query(
      'SELECT id, email, role, disabled_at IS NOT NULL AS disabled FROM users ORDER BY created_at',
    );
    return rows;
  }

  @Post()
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: NEW_USER })
  @ApiCreatedResponse({ schema: USER })
  @ApiResponse({ status: 409, schema: ERROR, description: 'The e-mail is taken' })
  async create(@Body() body: unknown, @Req() req: AuthedRequest): Promise<User> {
    const email = str(body, 'email').trim();
    const r = role((body as Record<string, unknown>).role);
    const password = str(body, 'password');
    return inTransaction(this.pool, (c) => createUser(c, req.user!.id, email, r, password));
  }

  @Patch(':id')
  @ApiHeader({ name: 'X-Kurzhaar-CSRF', required: true, schema: { type: 'string', enum: ['1'] } })
  @ApiBody({ schema: USER_CHANGE })
  @ApiOkResponse({ schema: USER_ROW })
  @ApiResponse({ status: 409, schema: ERROR, description: 'Would leave no active owner' })
  async update(@Param('id') id: string, @Body() body: unknown, @Req() req: AuthedRequest): Promise<User & { disabled: boolean }> {
    const b = (body ?? {}) as Record<string, unknown>;
    const newRole = b.role === undefined ? undefined : role(b.role);
    if (b.disabled !== undefined && typeof b.disabled !== 'boolean') throw badRequest('disabled must be a boolean');
    const disable = b.disabled as boolean | undefined;
    if (!/^[0-9a-f-]{36}$/.test(id)) throw new HttpException({ statusCode: 404, message: 'no such user' }, 404);
    return inTransaction(this.pool, async (c) => {
      // Lock the active owners, so two requests cannot remove the last one between them.
      const owners = (await c.query<{ id: string }>("SELECT id FROM users WHERE role = 'owner' AND disabled_at IS NULL FOR UPDATE")).rows;
      const { rows } = await c.query<User & { disabled: boolean }>(
        'SELECT id, email, role, disabled_at IS NOT NULL AS disabled FROM users WHERE id = $1 FOR UPDATE',
        [id],
      );
      const user = rows[0];
      if (!user) throw new HttpException({ statusCode: 404, message: 'no such user' }, 404);
      const losesOwner = user.role === 'owner' && !user.disabled && ((newRole && newRole !== 'owner') || disable === true);
      if (losesOwner && owners.length <= 1) {
        throw new HttpException({ statusCode: 409, message: 'the last active owner cannot be demoted or disabled' }, 409);
      }
      const { rows: updated } = await c.query<User & { disabled: boolean }>(
        `UPDATE users SET role = COALESCE($2, role),
           disabled_at = CASE WHEN $3::boolean IS NULL THEN disabled_at WHEN $3 THEN COALESCE(disabled_at, now()) ELSE NULL END
         WHERE id = $1 RETURNING id, email, role, disabled_at IS NOT NULL AS disabled`,
        [id, newRole ?? null, disable ?? null],
      );
      if (disable) await c.query('UPDATE refresh_sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL', [id]);
      await audit(c, { actor: req.user!.id, action: 'user.update', target: id, details: { role: newRole, disabled: disable } });
      return updated[0]!;
    });
  }
}
