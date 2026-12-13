// JSON schemas of the answers, for the OpenAPI document (ADR-KHRB).
import type { OpenAPIObject } from '@nestjs/swagger';
type SchemaObject = NonNullable<NonNullable<OpenAPIObject['components']>['schemas']>[string] & object;

export const ERROR = {
  type: 'object',
  required: ['statusCode', 'message'],
  properties: { statusCode: { type: 'integer' }, message: { type: 'string' } },
};

export const SITE = {
  type: 'object',
  required: ['id', 'name', 'timezone'],
  properties: { id: { type: 'string' }, name: { type: 'string' }, timezone: { type: 'string' } },
};

export const SUMMARY = {
  type: 'object',
  required: ['visitors', 'views', 'customEvents', 'visits', 'bounceRate', 'avgVisitDurationMs'],
  properties: {
    visitors: { type: 'integer', description: 'Distinct daily visitors: a returning person counts once per day.' },
    views: { type: 'integer' },
    customEvents: { type: 'integer' },
    visits: { type: 'integer' },
    bounceRate: { type: 'number', description: 'Share of visits with one pageview and no custom event, from 0 to 1.' },
    avgVisitDurationMs: { type: 'integer' },
  },
};

export const SERIES = {
  type: 'object',
  required: ['interval', 'points'],
  properties: {
    interval: { type: 'string', enum: ['day', 'hour'] },
    points: {
      type: 'array',
      items: {
        type: 'object',
        required: ['time', 'views', 'visitors', 'customEvents'],
        properties: {
          time: { type: 'string', description: '`YYYY-MM-DD`, or `YYYY-MM-DDTHH:00:00Z` in an hourly series.' },
          views: { type: 'integer' },
          visitors: { type: 'integer' },
          customEvents: { type: 'integer' },
        },
      },
    },
  },
};

const rows = (properties: Record<string, SchemaObject>): SchemaObject => ({
  type: 'object',
  required: ['rows'],
  properties: { rows: { type: 'array', items: { type: 'object', required: Object.keys(properties), properties } } },
});

export const PAGE_ROWS = rows({ path: { type: 'string' }, views: { type: 'integer' }, visitors: { type: 'integer' } });
export const REFERRER_ROWS = rows({ referrer: { type: 'string' }, views: { type: 'integer' }, visitors: { type: 'integer' } });
export const COUNTRY_ROWS = rows({ country: { type: 'string' }, views: { type: 'integer' }, visitors: { type: 'integer' } });
export const VISIT_PAGE_ROWS = rows({ path: { type: 'string' }, visits: { type: 'integer' }, bounces: { type: 'integer' } });

export const FRESHNESS = {
  type: 'object',
  required: ['lastEventAt'],
  properties: {
    lastEventAt: {
      type: ['string', 'null'],
      description: 'UTC time of the newest stored event, `YYYY-MM-DDTHH:MM:SS.mmmZ`; null when the site has no stored event of the last 30 days.',
    },
  },
};
