// spec: REQ-WEB-NC60, REQ-WEB-4BVA
// The periods of the statistics screen. Every date is a UTC day.

export type Preset = 'today' | '7d' | '30d' | 'custom';

export interface Range {
  from: string;
  to: string;
}

const DAY_MS = 86_400_000;
export const MAX_DAYS = 400;

/** Days since 1970-01-01 of a `YYYY-MM-DD` text, or undefined when it is not an existing date. */
export function parseDay(text: string | null | undefined): number | undefined {
  if (typeof text !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(text)) return undefined;
  const year = Number(text.slice(0, 4));
  const month = Number(text.slice(5, 7));
  const date = Number(text.slice(8, 10));
  if (year < 1970 || year > 2100 || month < 1 || month > 12 || date < 1) return undefined;
  const ms = Date.UTC(year, month - 1, date);
  return formatDay(ms / DAY_MS) === text ? ms / DAY_MS : undefined;
}

export function formatDay(day: number): string {
  return new Date(day * DAY_MS).toISOString().slice(0, 10);
}

/** The UTC day that contains `nowMs`. */
export function today(nowMs: number): number {
  return Math.floor(nowMs / DAY_MS);
}

/** The range of a preset; today, the last 7 days and the last 30 days all end today (UTC). */
export function rangeFor(preset: Exclude<Preset, 'custom'>, nowMs: number): Range {
  const end = today(nowMs);
  const length = preset === 'today' ? 1 : preset === '7d' ? 7 : 30;
  return { from: formatDay(end - length + 1), to: formatDay(end) };
}

/** The period of the same length that ends the day before `range` starts; undefined when it would start before 1970. */
export function previousRange(range: Range): Range | undefined {
  const a = parseDay(range.from);
  const b = parseDay(range.to);
  if (a === undefined || b === undefined) return undefined;
  const from = parseDay(formatDay(a - (b - a + 1)));
  return from === undefined ? undefined : { from: formatDay(from), to: formatDay(a - 1) };
}

export type Checked = { ok: true; range: Range } | { ok: false; message: string };

/** Two dates typed by the user, checked the way the API checks them. */
export function checkRange(from: string, to: string): Checked {
  const a = parseDay(from);
  const b = parseDay(to);
  if (a === undefined || b === undefined) return { ok: false, message: 'Enter both dates as YYYY-MM-DD, between 1970 and 2100.' };
  if (b < a) return { ok: false, message: 'The last day must not be before the first day.' };
  if (b - a + 1 > MAX_DAYS) return { ok: false, message: `A period covers at most ${MAX_DAYS} days.` };
  return { ok: true, range: { from, to } };
}

/** A short period is shown by the hour, a longer one by the day. */
export function intervalFor(range: Range): 'hour' | 'day' {
  return parseDay(range.to)! - parseDay(range.from)! + 1 <= 2 ? 'hour' : 'day';
}

export interface Selection {
  site: string | undefined;
  preset: Preset;
  from: string;
  to: string;
  compare: boolean;
}

/** The selection kept in the address, so that a page can be shared or reloaded. */
export function readSelection(search: string, nowMs: number): Selection {
  const q = new URLSearchParams(search);
  const p = q.get('period');
  const preset: Preset = p === 'today' || p === '7d' || p === '30d' || p === 'custom' ? p : '7d';
  const fallback = rangeFor('7d', nowMs);
  const from = q.get('from') ?? fallback.from;
  const to = q.get('to') ?? fallback.to;
  return { site: q.get('site') ?? undefined, preset, from, to, compare: q.get('compare') === '1' };
}

export function writeSelection(s: Selection): string {
  const q = new URLSearchParams();
  if (s.site) q.set('site', s.site);
  q.set('period', s.preset);
  if (s.preset === 'custom') {
    q.set('from', s.from);
    q.set('to', s.to);
  }
  if (s.compare) q.set('compare', '1');
  return `?${q.toString()}`;
}
