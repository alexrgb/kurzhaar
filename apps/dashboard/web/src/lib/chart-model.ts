// spec: REQ-WEB-NC60
// The geometry of the chart, apart from React so that it can be tested.
import type { Point } from './types.ts';

export const WIDTH = 720;
export const HEIGHT = 240;
export const MARGIN = { top: 12, right: 12, bottom: 28, left: 44 };

/** The top of the scale: a round number at or above the largest value, at least 4. */
export function niceMax(value: number): number {
  if (value <= 4) return 4;
  const magnitude = 10 ** Math.floor(Math.log10(value));
  for (const step of [1, 2, 2.5, 5, 10]) {
    if (step * magnitude >= value) return step * magnitude;
  }
  return 10 * magnitude;
}

export interface Bar {
  x: number;
  y: number;
  width: number;
  height: number;
  point: Point;
}

export interface Model {
  max: number;
  ticks: number[];
  bars: Bar[];
  /** The visitors line, as the points of an SVG polyline. */
  line: string;
}

export function model(points: Point[]): Model {
  const inner = { w: WIDTH - MARGIN.left - MARGIN.right, h: HEIGHT - MARGIN.top - MARGIN.bottom };
  const max = niceMax(Math.max(0, ...points.map((p) => Math.max(p.views, p.visitors))));
  const slot = points.length === 0 ? inner.w : inner.w / points.length;
  const width = Math.max(1, slot * 0.7);
  const y = (v: number) => MARGIN.top + inner.h - (v / max) * inner.h;
  const bars = points.map((point, i) => {
    const top = y(point.views);
    return { x: MARGIN.left + i * slot + (slot - width) / 2, y: top, width, height: MARGIN.top + inner.h - top, point };
  });
  const line = points.map((p, i) => `${(MARGIN.left + i * slot + slot / 2).toFixed(1)},${y(p.visitors).toFixed(1)}`).join(' ');
  return { max, ticks: [0, max / 4, max / 2, (max * 3) / 4, max], bars, line };
}

/** Which points get a label on the bottom axis: about six, evenly spread. */
export function labelIndexes(count: number): number[] {
  if (count <= 6) return Array.from({ length: count }, (_, i) => i);
  const step = Math.ceil(count / 6);
  return Array.from({ length: count }, (_, i) => i).filter((i) => i % step === 0);
}

export function yOf(max: number, value: number): number {
  const h = HEIGHT - MARGIN.top - MARGIN.bottom;
  return MARGIN.top + h - (value / max) * h;
}
