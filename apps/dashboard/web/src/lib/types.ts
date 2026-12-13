export type Role = 'viewer' | 'admin' | 'owner';

export interface Me {
  id: string;
  email: string;
  role: Role;
}

export interface Site {
  id: string;
  name: string;
  timezone: string;
}

export interface Summary {
  visitors: number;
  views: number;
  customEvents: number;
  visits: number;
  bounceRate: number;
  avgVisitDurationMs: number;
}

export interface Point {
  time: string;
  views: number;
  visitors: number;
  customEvents: number;
}

export interface Series {
  interval: 'day' | 'hour';
  points: Point[];
}

export interface Row {
  [column: string]: string | number;
}

export interface Report {
  summary: Summary;
  series: Series;
  pages: Row[];
  entryPages: Row[];
  exitPages: Row[];
  referrers: Row[];
  countries: Row[];
}
