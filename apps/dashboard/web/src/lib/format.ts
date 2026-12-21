// spec: REQ-WEB-NC60, REQ-WEB-4BVA
const number = new Intl.NumberFormat('en-US');

export function formatNumber(n: number): string {
  return number.format(n);
}

/** A share between 0 and 1 as a percentage with one decimal. */
export function formatPercent(rate: number): string {
  return `${(rate * 100).toFixed(1)}%`;
}

/** Milliseconds as `1m 23s`, `45s` or `0s`. */
export function formatDuration(ms: number): string {
  const total = Math.round(ms / 1000);
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  if (minutes === 0) return `${seconds}s`;
  return `${minutes}m ${String(seconds).padStart(2, '0')}s`;
}

/** `2026-03-01 10:05 UTC` for an ISO time. */
export function formatUtc(iso: string): string {
  return `${iso.slice(0, 10)} ${iso.slice(11, 16)} UTC`;
}

/** How long before `nowMs` an ISO time was, in words. */
export function ago(iso: string, nowMs: number): string {
  const seconds = Math.max(0, Math.round((nowMs - Date.parse(iso)) / 1000));
  if (seconds < 60) return 'just now';
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} minute${minutes === 1 ? '' : 's'} ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `${hours} hour${hours === 1 ? '' : 's'} ago`;
  const days = Math.floor(hours / 24);
  return `${days} days ago`;
}

/** A label for a point of a series: the day, or the hour of a day. */
export function pointLabel(time: string, interval: 'day' | 'hour'): string {
  return interval === 'hour' ? `${time.slice(5, 10)} ${time.slice(11, 13)}:00` : time;
}

export interface Change {
  text: string;
  direction: 'up' | 'down' | 'same' | 'new';
}

/** How a total changed: a percentage of the previous value, or percentage points for a rate. */
export function change(current: number, previous: number, kind: 'count' | 'rate'): Change {
  if (kind === 'rate') {
    const points = (current - previous) * 100;
    if (Math.abs(points) < 0.05) return { text: 'no change', direction: 'same' };
    return { text: `${points > 0 ? '+' : '−'}${Math.abs(points).toFixed(1)} points`, direction: points > 0 ? 'up' : 'down' };
  }
  if (previous === 0) return current === 0 ? { text: 'no change', direction: 'same' } : { text: 'new', direction: 'new' };
  const percent = ((current - previous) / previous) * 100;
  if (Math.abs(percent) < 0.05) return { text: 'no change', direction: 'same' };
  return { text: `${percent > 0 ? '+' : '−'}${Math.abs(percent).toFixed(1)}%`, direction: percent > 0 ? 'up' : 'down' };
}
