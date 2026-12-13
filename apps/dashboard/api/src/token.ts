// spec: REQ-DASHBOARD-1GGW
// Checks an access token of the admin backend (ADR-5F8M): Ed25519, issuer `kurzhaar-admin`.
// Only the public key is here, so this service cannot make a session.
import { verify, type KeyObject } from 'node:crypto';

const ISSUER = 'kurzhaar-admin';

export interface AccessClaims {
  sub: string;
  role: string;
  iat: number;
  exp: number;
  iss: string;
}

/** The claims of a valid, unexpired token, or undefined for anything else. */
export function verifyAccess(publicKey: KeyObject, token: string, nowS: number): AccessClaims | undefined {
  const parts = token.split('.');
  if (parts.length !== 3) return undefined;
  const [h, p, s] = parts as [string, string, string];
  try {
    const header = JSON.parse(Buffer.from(h, 'base64url').toString()) as { alg?: unknown };
    if (header.alg !== 'EdDSA') return undefined;
    if (!verify(null, Buffer.from(`${h}.${p}`), publicKey, Buffer.from(s, 'base64url'))) return undefined;
    const c = JSON.parse(Buffer.from(p, 'base64url').toString()) as AccessClaims;
    if (c.iss !== ISSUER || typeof c.sub !== 'string' || typeof c.role !== 'string' || typeof c.exp !== 'number' || c.exp <= nowS) return undefined;
    return c;
  } catch {
    return undefined;
  }
}
