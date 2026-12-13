// spec: REQ-WEB-NC60
import { HEIGHT, MARGIN, WIDTH, labelIndexes, model, yOf } from '../lib/chart-model.ts';
import { formatNumber, pointLabel } from '../lib/format.ts';
import type { Series } from '../lib/types.ts';

/** Views as bars and visitors as a line, over the days or hours of the period. */
export function Chart({ series }: { series: Series }) {
  const m = model(series.points);
  const labels = labelIndexes(series.points.length);
  return (
    <div>
      <svg className="chart" viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="img" aria-label="Views and visitors over time">
        {m.ticks.map((t) => (
          <g key={t}>
            <line className="grid" x1={MARGIN.left} x2={WIDTH - MARGIN.right} y1={yOf(m.max, t)} y2={yOf(m.max, t)} />
            <text x={MARGIN.left - 6} y={yOf(m.max, t) + 4} textAnchor="end">{formatNumber(t)}</text>
          </g>
        ))}
        {m.bars.map((b) => (
          <rect key={b.point.time} className="bar" x={b.x} y={b.y} width={b.width} height={b.height}>
            <title>{`${pointLabel(b.point.time, series.interval)} UTC: ${formatNumber(b.point.views)} views, ${formatNumber(b.point.visitors)} visitors`}</title>
          </rect>
        ))}
        <polyline className="line" points={m.line} />
        {labels.map((i) => {
          const b = m.bars[i]!;
          return (
            <text key={b.point.time} x={b.x + b.width / 2} y={HEIGHT - 8} textAnchor="middle">
              {pointLabel(b.point.time, series.interval)}
            </text>
          );
        })}
      </svg>
      <div className="legend">
        <span><i style={{ background: 'var(--accent)', opacity: 0.35 }} />Views</span>
        <span><i style={{ background: 'var(--accent-2)' }} />Visitors</span>
        <span>UTC</span>
      </div>
    </div>
  );
}
