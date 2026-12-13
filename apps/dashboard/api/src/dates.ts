// spec: REQ-DASHBOARD-PMGN
// UTC calendar dates as the public API reads them: `YYYY-MM-DD` between 1970 and 2100, and nothing else.

const DAY_MS = 86_400_000;

/** Days since 1970-01-01, or undefined when the text is not an existing date in range. */
export function parseDay(text: string | undefined): number | undefined {
  if (typeof text !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(text)) return undefined;
  const year = Number(text.slice(0, 4));
  const month = Number(text.slice(5, 7));
  const date = Number(text.slice(8, 10));
  if (year < 1970 || year > 2100 || month < 1 || month > 12 || date < 1) return undefined;
  const ms = Date.UTC(year, month - 1, date);
  // 31 April would turn into 1 May; only a date that survives the round trip exists.
  return formatDay(ms / DAY_MS) === text ? ms / DAY_MS : undefined;
}

export function formatDay(day: number): string {
  return new Date(day * DAY_MS).toISOString().slice(0, 10);
}
