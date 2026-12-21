// spec: REQ-WEB-NC60, REQ-WEB-4BVA
'use client';
import { useCallback, useEffect, useMemo, useState } from 'react';
import type { Session } from '@kurzhaar/web-shared/session';
import { Unauthorized, type Api } from '../lib/api.ts';
import { ago, change, formatDuration, formatNumber, formatPercent, formatUtc } from '../lib/format.ts';
import { checkRange, intervalFor, previousRange, rangeFor, readSelection, writeSelection, type Preset, type Selection } from '../lib/period.ts';
import type { Me, Report, Site, Summary } from '../lib/types.ts';
import { Chart } from './Chart.tsx';
import { TopList } from './TopList.tsx';

type Load<T> = { state: 'loading' } | { state: 'failed'; message: string } | { state: 'ready'; value: T };

const PRESETS: { id: Preset; label: string }[] = [
  { id: 'today', label: 'Today' },
  { id: '7d', label: '7 days' },
  { id: '30d', label: '30 days' },
  { id: 'custom', label: 'Dates' },
];

export function Dashboard({ api, session, me, adminUrl, onSignedOut }: { api: Api; session: Session; me: Me; adminUrl: string; onSignedOut: () => void }) {
  const [sites, setSites] = useState<Load<Site[]>>({ state: 'loading' });
  const [sel, setSel] = useState<Selection>(() => readSelection(window.location.search, Date.now()));
  const [draft, setDraft] = useState({ from: sel.from, to: sel.to });
  const [rangeError, setRangeError] = useState<string>();
  const [report, setReport] = useState<Load<Report>>({ state: 'loading' });
  const [previous, setPrevious] = useState<Load<Summary>>({ state: 'loading' });
  const [fresh, setFresh] = useState<string | null | undefined>();
  const [reload, setReload] = useState(0);

  const lost = useCallback((e: unknown) => (e instanceof Unauthorized ? (onSignedOut(), true) : false), [onSignedOut]);

  useEffect(() => {
    api.sites().then((value) => setSites({ state: 'ready', value }), (e) => { if (!lost(e)) setSites({ state: 'failed', message: 'The sites cannot be loaded.' }); });
  }, [api, lost, reload]);

  const siteList = sites.state === 'ready' ? sites.value : [];
  const site = sel.site && siteList.some((s) => s.id === sel.site) ? sel.site : siteList[0]?.id;

  const range = useMemo(() => {
    if (sel.preset !== 'custom') return rangeFor(sel.preset, Date.now());
    const c = checkRange(sel.from, sel.to);
    return c.ok ? c.range : rangeFor('7d', Date.now());
  }, [sel, reload]);

  const before = useMemo(() => (sel.compare ? previousRange(range) : undefined), [sel.compare, range]);

  useEffect(() => {
    window.history.replaceState(null, '', writeSelection({ ...sel, site }));
  }, [sel, site]);

  useEffect(() => {
    if (!site) return;
    const abort = new AbortController();
    setReport({ state: 'loading' }); // never leave the numbers of another site or period on the screen
    setFresh(undefined);
    api.report(site, range.from, range.to, intervalFor(range), abort.signal).then(
      (value) => setReport({ state: 'ready', value }),
      (e) => { if (!abort.signal.aborted && !lost(e)) setReport({ state: 'failed', message: e instanceof Error ? e.message : 'The report cannot be loaded.' }); },
    );
    setPrevious({ state: 'loading' });
    if (before) {
      api.summary(site, before.from, before.to, abort.signal).then(
        (value) => setPrevious({ state: 'ready', value }),
        (e) => { if (!abort.signal.aborted && !lost(e)) setPrevious({ state: 'failed', message: 'The previous period cannot be loaded.' }); },
      );
    }
    api.freshness(site).then((v) => !abort.signal.aborted && setFresh(v), () => undefined);
    return () => abort.abort();
  }, [api, site, range, before, lost, reload]);

  function choose(preset: Preset) {
    setRangeError(undefined);
    setSel({ ...sel, preset });
  }

  function applyDates(e: React.FormEvent) {
    e.preventDefault();
    const c = checkRange(draft.from, draft.to);
    if (!c.ok) return setRangeError(c.message);
    setRangeError(undefined);
    setSel({ ...sel, preset: 'custom', from: draft.from, to: draft.to });
  }

  async function signOut() {
    await session.signOut();
    onSignedOut();
  }

  return (
    <>
      <header className="bar">
        <span className="brand">Kurzhaar</span>
        <nav>
          {me.role !== 'viewer' && <a href={adminUrl}>Admin</a>}
          <span>{me.email}</span>
          <button onClick={signOut}>Sign out</button>
        </nav>
      </header>
      <main>
        {sites.state === 'failed' && <p role="alert" className="error">{sites.message} <button onClick={() => setReload((n) => n + 1)}>Try again</button></p>}
        {sites.state === 'ready' && siteList.length === 0 && <p className="card">There are no sites yet. {me.role !== 'viewer' ? <>Add one in the <a href={adminUrl}>admin</a>.</> : 'Ask an administrator to add one.'}</p>}
        {site && (
          <>
            <div className="controls">
              <label>Site
                <select value={site} onChange={(e) => setSel({ ...sel, site: e.target.value })}>
                  {siteList.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
                </select>
              </label>
              <div className="periods" role="group" aria-label="Period">
                {PRESETS.map((p) => <button key={p.id} aria-pressed={sel.preset === p.id} onClick={() => choose(p.id)}>{p.label}</button>)}
              </div>
              {sel.preset === 'custom' && (
                <form className="controls" onSubmit={applyDates}>
                  <label>From<input value={draft.from} onChange={(e) => setDraft({ ...draft, from: e.target.value })} placeholder="YYYY-MM-DD" /></label>
                  <label>To<input value={draft.to} onChange={(e) => setDraft({ ...draft, to: e.target.value })} placeholder="YYYY-MM-DD" /></label>
                  <button>Show</button>
                </form>
              )}
              <label className="check"><input type="checkbox" checked={sel.compare} onChange={(e) => setSel({ ...sel, compare: e.target.checked })} />Compare with the previous period</label>
              <span className="muted">{range.from === range.to ? range.from : `${range.from} to ${range.to}`} (UTC)</span>
            </div>
            {rangeError && <p role="alert" className="error">{rangeError}</p>}
            <p className="muted" aria-live="polite">
              {fresh === undefined ? '' : fresh === null ? 'No events stored in the last 30 days.' : `Newest event: ${formatUtc(fresh)} (${ago(fresh, Date.now())}).`}
            </p>
            {report.state === 'loading' && <p className="muted">Loading…</p>}
            {report.state === 'failed' && <p role="alert" className="error">{report.message} <button onClick={() => setReload((n) => n + 1)}>Try again</button></p>}
            {sel.compare && !before && <p className="muted">The comparison is unavailable: the previous period would start before 1970.</p>}
            {report.state === 'ready' && <Report value={report.value} compare={sel.compare && before ? { range: before, previous } : undefined} />}
          </>
        )}
      </main>
    </>
  );
}

function Report({ value, compare }: { value: Report; compare: { range: { from: string; to: string }; previous: Load<Summary> } | undefined }) {
  const s = value.summary;
  const empty = s.views === 0 && s.customEvents === 0;
  const p = compare?.previous.state === 'ready' ? compare.previous.value : undefined;
  const totals: { name: string; value: string; was?: string; change?: ReturnType<typeof change> }[] = [
    { name: 'Visitors', value: formatNumber(s.visitors), was: p && formatNumber(p.visitors), change: p && change(s.visitors, p.visitors, 'count') },
    { name: 'Page views', value: formatNumber(s.views), was: p && formatNumber(p.views), change: p && change(s.views, p.views, 'count') },
    { name: 'Visits', value: formatNumber(s.visits), was: p && formatNumber(p.visits), change: p && change(s.visits, p.visits, 'count') },
    { name: 'Bounce rate', value: formatPercent(s.bounceRate), was: p && formatPercent(p.bounceRate), change: p && change(s.bounceRate, p.bounceRate, 'rate') },
    { name: 'Visit duration', value: formatDuration(s.avgVisitDurationMs), was: p && formatDuration(p.avgVisitDurationMs), change: p && change(s.avgVisitDurationMs, p.avgVisitDurationMs, 'count') },
    { name: 'Custom events', value: formatNumber(s.customEvents), was: p && formatNumber(p.customEvents), change: p && change(s.customEvents, p.customEvents, 'count') },
  ];
  return (
    <>
      {empty && <p className="card">No events in this period. The numbers below are zero.</p>}
      {compare && <p className="muted">Compared with {compare.range.from === compare.range.to ? compare.range.from : `${compare.range.from} to ${compare.range.to}`} (UTC).{compare.previous.state === 'loading' && ' Loading…'}{compare.previous.state === 'failed' && ` ${compare.previous.message} The comparison is unavailable.`}</p>}
      <div className="totals">
        {totals.map((x) => (
          <div className="card" key={x.name}>
            <div className="value">{x.value}</div>
            <div className="name">{x.name}</div>
            {x.change && <div className={`delta ${x.change.direction}`}>{x.change.text} <span className="muted">(was {x.was})</span></div>}
          </div>
        ))}
      </div>
      <section className="card"><Chart series={value.series} /></section>
      <div className="lists">
        <TopList title="Pages" rows={value.pages} columns={[{ key: 'path', title: 'Page' }, { key: 'views', title: 'Views' }, { key: 'visitors', title: 'Visitors' }]} />
        <TopList title="Entry pages" rows={value.entryPages} columns={[{ key: 'path', title: 'Page' }, { key: 'visits', title: 'Visits' }, { key: 'bounces', title: 'Bounces' }]} />
        <TopList title="Exit pages" rows={value.exitPages} columns={[{ key: 'path', title: 'Page' }, { key: 'visits', title: 'Visits' }, { key: 'bounces', title: 'Bounces' }]} />
        <TopList title="Referrers" rows={value.referrers} columns={[{ key: 'referrer', title: 'Source' }, { key: 'views', title: 'Views' }, { key: 'visitors', title: 'Visitors' }]} />
        <TopList title="Countries" rows={value.countries} columns={[{ key: 'country', title: 'Country' }, { key: 'views', title: 'Views' }, { key: 'visitors', title: 'Visitors' }]} />
      </div>
    </>
  );
}
