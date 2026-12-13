// spec: REQ-ADMIN-ZSQR, REQ-ADMIN-KB5M
// Access tokens are JWTs signed with Ed25519 (ADR-0GM5); refresh tokens are random and
// stored only as their SHA-256.
import { createHash, createPrivateKey, createPublicKey, randomBytes, sign, verify, type KeyObject } from 'node:crypto';
import { ConfigError } from './config.ts';

export const ACCESS_TTL_S = 15 * 60;
export const REFRESH_TTL_S = 7 * 24 * 3600;
const ISSUER = 'kurzhaar-admin';

export interface AccessClaims {
  sub: string;
  role: string;
  iat: number;
  exp: number;
  iss: string;
}

const b64url = (b: Buffer | string) => Buffer.from(b).toString('base64url');

export class SessionKey {
  readonly #private: KeyObject;
  readonly publicKey: KeyObject;

  private constructor(key: KeyObject) {
    this.#private = key;
    this.publicKey = createPublicKey(key);
  }

  /** From 64 hex characters, the 32-byte Ed25519 seed (`openssl rand -hex 32`). */
  static fromHex(name: string, hex: string): SessionKey {
    if (!/^[0-9a-fA-F]{64}$/.test(hex)) throw new ConfigError(`${name} must be 64 hex characters (openssl rand -hex 32)`);
    const der = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.from(hex, 'hex')]);
    return new SessionKey(createPrivateKey({ key: der, format: 'der', type: 'pkcs8' }));
  }

  /** The raw 32-byte Ed25519 public key as 64 hex characters. */
  publicKeyHex(): string {
    const der = this.publicKey.export({ format: 'der', type: 'spki' });
    return der.subarray(der.length - 32).toString('hex');
  }

  toString(): string {
    return 'SessionKey(***)';
  }
  toJSON(): string {
    return '***';
  }
  [Symbol.for('nodejs.util.inspect.custom')](): string {
    return 'SessionKey(***)';
  }

  signAccess(sub: string, role: string, nowS: number): string {
    const header = b64url(JSON.stringify({ alg: 'EdDSA', typ: 'JWT' }));
    const claims: AccessClaims = { sub, role, iat: nowS, exp: nowS + ACCESS_TTL_S, iss: ISSUER };
    const body = `${header}.${b64url(JSON.stringify(claims))}`;
    return `${body}.${b64url(sign(null, Buffer.from(body), this.#private))}`;
  }

  /** The claims of a valid, unexpired token, or undefined. */
  verifyAccess(token: string, nowS: number): AccessClaims | undefined {
    const parts = token.split('.');
    if (parts.length !== 3) return undefined;
    const [h, p, s] = parts as [string, string, string];
    try {
      const header = JSON.parse(Buffer.from(h, 'base64url').toString());
      if (header.alg !== 'EdDSA') return undefined;
      if (!verify(null, Buffer.from(`${h}.${p}`), this.publicKey, Buffer.from(s, 'base64url'))) return undefined;
      const c = JSON.parse(Buffer.from(p, 'base64url').toString()) as AccessClaims;
      if (c.iss !== ISSUER || typeof c.sub !== 'string' || typeof c.exp !== 'number' || c.exp <= nowS) return undefined;
      return c;
    } catch {
      return undefined;
    }
  }
}

export function newRefreshToken(): string {
  return randomBytes(32).toString('base64url');
}

export function sha256hex(s: string): string {
  return createHash('sha256').update(s).digest('hex');
}
