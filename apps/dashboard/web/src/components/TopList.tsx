// spec: REQ-WEB-NC60
import { formatNumber } from '../lib/format.ts';
import type { Row } from '../lib/types.ts';

export interface Column {
  key: string;
  title: string;
}

/** A top list: the first column names the row, the others are numbers. */
export function TopList({ title, rows, columns }: { title: string; rows: Row[]; columns: Column[] }) {
  const [name, ...numbers] = columns as [Column, ...Column[]];
  return (
    <section className="card">
      <h2>{title}</h2>
      {rows.length === 0 ? (
        <p className="muted">No data in this period.</p>
      ) : (
        <table>
          <thead>
            <tr>
              <th>{name.title}</th>
              {numbers.map((c) => <th key={c.key} className="n">{c.title}</th>)}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, i) => (
              <tr key={i}>
                <td className="path" title={String(row[name.key])}>{String(row[name.key]) || '(direct)'}</td>
                {numbers.map((c) => <td key={c.key} className="n">{formatNumber(Number(row[c.key]))}</td>)}
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
