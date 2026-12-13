// spec: REQ-DASHBOARD-1GGW
// Every route answers only a request with an unexpired access token of the admin backend, in the
// `kz_access` cookie. The role is not checked: every signed-in user sees every site (ADR-FW1N).
import { HttpException, Inject, Injectable, SetMetadata, type CanActivate, type ExecutionContext } from '@nestjs/common';
import { Reflector } from '@nestjs/core';
import type { KeyObject } from 'node:crypto';
import type { Request } from 'express';
import { verifyAccess, type AccessClaims } from './token.ts';

export const PUBLIC_KEY = Symbol('SessionPublicKey');
export const CLOCK = Symbol('Clock');

const PUBLIC = 'kurzhaar:public';
/** No session needed. */
export const Public = () => SetMetadata(PUBLIC, true);

const ACCESS_COOKIE = 'kz_access';

function cookie(req: Request, name: string): string | undefined {
  for (const part of (req.headers.cookie ?? '').split(';')) {
    const i = part.indexOf('=');
    if (i > 0 && part.slice(0, i).trim() === name) return part.slice(i + 1).trim();
  }
  return undefined;
}

@Injectable()
export class AuthGuard implements CanActivate {
  constructor(
    @Inject(Reflector) private readonly reflector: Reflector,
    @Inject(PUBLIC_KEY) private readonly key: KeyObject,
    @Inject(CLOCK) private readonly clock: () => number,
  ) {}

  canActivate(ctx: ExecutionContext): boolean {
    if (this.reflector.getAllAndOverride<boolean>(PUBLIC, [ctx.getHandler(), ctx.getClass()])) return true;
    const req = ctx.switchToHttp().getRequest<Request & { claims?: AccessClaims }>();
    const token = cookie(req, ACCESS_COOKIE);
    const claims = token && verifyAccess(this.key, token, Math.floor(this.clock() / 1000));
    if (!claims) throw new HttpException({ statusCode: 401, message: 'not signed in' }, 401);
    req.claims = claims;
    return true;
  }
}
