// JSON schemas of the admin API's bodies, for the OpenAPI document (ADR-KHRB, REQ-ADMIN-1D0D).
// The controllers validate by hand; these describe what they accept and return.
import type { SchemaObject } from '@nestjs/swagger';

const time = { type: 'string', format: 'date-time' } as const;
const nullableTime = { type: 'string', format: 'date-time', nullable: true } as const;

export const ROLE: SchemaObject = { type: 'string', enum: ['viewer', 'admin', 'owner'] };
export const SCOPE: SchemaObject = { type: 'string', enum: ['read:stats', 'read:events', 'stream:read'] };

export const ERROR: SchemaObject = {
  type: 'object',
  required: ['statusCode', 'message'],
  properties: { statusCode: { type: 'integer' }, message: { type: 'string' } },
};

export const SIGN_IN: SchemaObject = {
  type: 'object',
  required: ['email', 'password'],
  properties: { email: { type: 'string' }, password: { type: 'string' } },
};

export const PASSWORD_CHANGE: SchemaObject = {
  type: 'object',
  required: ['currentPassword', 'newPassword'],
  properties: { currentPassword: { type: 'string' }, newPassword: { type: 'string', minLength: 12 } },
};

export const USER: SchemaObject = {
  type: 'object',
  required: ['id', 'email', 'role'],
  properties: { id: { type: 'string', format: 'uuid' }, email: { type: 'string' }, role: ROLE },
};

export const USER_ROW: SchemaObject = {
  ...USER,
  required: ['id', 'email', 'role', 'disabled'],
  properties: { ...USER.properties, disabled: { type: 'boolean' } },
};

export const NEW_USER: SchemaObject = {
  type: 'object',
  required: ['email', 'role', 'password'],
  properties: { email: { type: 'string' }, role: ROLE, password: { type: 'string', minLength: 12 } },
};

export const USER_CHANGE: SchemaObject = {
  type: 'object',
  properties: { role: ROLE, disabled: { type: 'boolean' } },
};

export const SITE_KEY: SchemaObject = {
  type: 'object',
  required: ['key', 'createdAt', 'revokedAt'],
  properties: { key: { type: 'string', pattern: '^[A-Za-z0-9_-]+$' }, createdAt: time, revokedAt: nullableTime },
};

export const SITE: SchemaObject = {
  type: 'object',
  required: ['id', 'name', 'timezone', 'enabled', 'createdAt'],
  properties: {
    id: { type: 'string', pattern: '^[a-z0-9][a-z0-9_-]{0,63}$', description: 'Generated once, never changes' },
    name: { type: 'string', maxLength: 200 },
    timezone: { type: 'string', description: 'IANA time zone name' },
    enabled: { type: 'boolean' },
    createdAt: time,
    keys: { type: 'array', items: SITE_KEY, description: 'In single-site answers' },
  },
};

export const NEW_SITE: SchemaObject = {
  type: 'object',
  required: ['name'],
  properties: { name: { type: 'string', maxLength: 200 }, timezone: { type: 'string', default: 'UTC' } },
};

export const SITE_CHANGE: SchemaObject = {
  type: 'object',
  properties: { name: { type: 'string', maxLength: 200 }, timezone: { type: 'string' }, enabled: { type: 'boolean' } },
};

export const API_KEY: SchemaObject = {
  type: 'object',
  required: ['id', 'prefix', 'name', 'scopes', 'siteIds', 'createdAt', 'expiresAt', 'revokedAt'],
  properties: {
    id: { type: 'string', format: 'uuid' },
    prefix: { type: 'string', description: 'The first 12 characters of the key' },
    name: { type: 'string' },
    scopes: { type: 'array', items: SCOPE },
    siteIds: { type: 'array', items: { type: 'string' }, description: 'Empty means every site' },
    createdAt: time,
    expiresAt: nullableTime,
    revokedAt: nullableTime,
  },
};

export const NEW_API_KEY: SchemaObject = {
  ...API_KEY,
  required: [...(API_KEY.required ?? []), 'key'],
  properties: { ...API_KEY.properties, key: { type: 'string', pattern: '^kz_live_[0-9A-Za-z]{32}$', description: 'Shown only in this answer' } },
};

export const API_KEY_REQUEST: SchemaObject = {
  type: 'object',
  required: ['name', 'scopes'],
  properties: {
    name: { type: 'string', maxLength: 200 },
    scopes: { type: 'array', items: SCOPE, minItems: 1 },
    siteIds: { type: 'array', items: { type: 'string' } },
    expiresAt: { ...time, description: 'In the future' },
  },
};

export const STATUS: SchemaObject = { type: 'object', required: ['status'], properties: { status: { type: 'string' } } };
