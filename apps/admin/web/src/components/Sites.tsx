// spec: REQ-WEB-GM5B
'use client';
import { useMemo, useState } from 'react';
import type { Api } from '../lib/api.ts';
import { timeZones } from '../lib/rules.ts';
import type { Site } from '../lib/types.ts';
import { useAction, useLoad } from './hooks.ts';

export function Sites({ api, onSignedOut }: { api: Api; onSignedOut: () => void }) {
  const [sites, reload] = useLoad(() => api.sites(), onSignedOut);
  const zones = useMemo(timeZones, []);
  const [name, setName] = useState('');
  const [zone, setZone] = useState('UTC');
  const create = useAction(onSignedOut);

  return (
    <div className="stack">
      <form className="card controls" onSubmit={(e) => { e.preventDefault(); void create.run(() => api.createSite(name.trim(), zone), () => { setName(''); reload(); }); }}>
        <label>New site<input required maxLength={200} value={name} onChange={(e) => setName(e.target.value)} placeholder="Name" /></label>
        <label>Time zone
          <select value={zone} onChange={(e) => setZone(e.target.value)}>{zones.map((z) => <option key={z}>{z}</option>)}</select>
        </label>
        <button className="primary" disabled={create.busy || name.trim() === ''}>Add site</button>
        {create.error && <span role="alert" className="error">{create.error}</span>}
      </form>
      {sites.state === 'loading' && <p className="muted">Loading…</p>}
      {sites.state === 'failed' && <p role="alert" className="error">{sites.message} <button onClick={reload}>Try again</button></p>}
      {sites.state === 'ready' && sites.value.length === 0 && <p className="card">No sites yet. Add the first one above.</p>}
      {sites.state === 'ready' && sites.value.map((s) => <SiteCard key={s.id} api={api} site={s} zones={zones} onSignedOut={onSignedOut} onChanged={reload} />)}
    </div>
  );
}

function SiteCard({ api, site, zones, onSignedOut, onChanged }: { api: Api; site: Site; zones: string[]; onSignedOut: () => void; onChanged: () => void }) {
  const [open, setOpen] = useState(false);
  const [detail, reloadDetail] = useLoad(() => (open ? api.site(site.id) : Promise.resolve(site)), onSignedOut, [open, site]);
  const [name, setName] = useState(site.name);
  const [confirm, setConfirm] = useState(false);
  const act = useAction(onSignedOut);

  const refresh = () => { onChanged(); reloadDetail(); };
  const keys = detail.state === 'ready' ? (detail.value.keys ?? []) : [];

  return (
    <section className="card stack" aria-label={site.name}>
      <div className="controls" style={{ justifyContent: 'space-between', marginBottom: 0 }}>
        <div>
          <strong>{site.name}</strong> {!site.enabled && <span className="badge off">disabled</span>}
          <div className="muted">id <code>{site.id}</code> · {site.timezone}</div>
        </div>
        <button aria-expanded={open} onClick={() => setOpen(!open)}>{open ? 'Hide' : 'Manage'}</button>
      </div>
      {open && (
        <>
          <form className="controls" onSubmit={(e) => { e.preventDefault(); void act.run(() => api.updateSite(site.id, { name: name.trim() }), refresh); }}>
            <label>Name<input required maxLength={200} value={name} onChange={(e) => setName(e.target.value)} /></label>
            <button disabled={act.busy || name.trim() === '' || name.trim() === site.name}>Rename</button>
            <label>Time zone
              <select value={site.timezone} onChange={(e) => void act.run(() => api.updateSite(site.id, { timezone: e.target.value }), refresh)}>
                {(zones.includes(site.timezone) ? zones : [site.timezone, ...zones]).map((z) => <option key={z}>{z}</option>)}
              </select>
            </label>
            <button disabled={act.busy} onClick={(e) => { e.preventDefault(); void act.run(() => api.updateSite(site.id, { enabled: !site.enabled }), refresh); }}>
              {site.enabled ? 'Disable collection' : 'Enable collection'}
            </button>
          </form>
          <h2>Site keys</h2>
          <p className="muted">The tracker on your website sends events with one of these keys. Add a new key before you revoke the old one.</p>
          {detail.state === 'loading' && <p className="muted">Loading…</p>}
          {detail.state === 'failed' && <p role="alert" className="error">{detail.message} <button onClick={reloadDetail}>Try again</button></p>}
          {detail.state === 'ready' && (
            <table>
              <thead><tr><th>Key</th><th>Created (UTC)</th><th /></tr></thead>
              <tbody>
                {keys.map((k) => (
                  <tr key={k.key}>
                    <td><code>{k.key}</code> {k.revokedAt && <span className="badge off">revoked</span>}</td>
                    <td>{k.createdAt.slice(0, 16).replace('T', ' ')}</td>
                    <td className="actions">{!k.revokedAt && <button className="danger" disabled={act.busy} onClick={() => void act.run(() => api.revokeSiteKey(site.id, k.key), refresh)}>Revoke</button>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <div className="row-actions" style={{ justifyContent: 'space-between' }}>
            <button disabled={act.busy} onClick={() => void act.run(() => api.addSiteKey(site.id), refresh)}>Add a key</button>
            {confirm ? (
              <span className="row-actions">
                <span className="error">Delete this site and stop collecting for it?</span>
                <button className="danger" disabled={act.busy} onClick={() => void act.run(() => api.deleteSite(site.id), onChanged)}>Yes, delete</button>
                <button onClick={() => setConfirm(false)}>Cancel</button>
              </span>
            ) : (
              <button className="danger" onClick={() => setConfirm(true)}>Delete site</button>
            )}
          </div>
          {act.error && <p role="alert" className="error">{act.error}</p>}
        </>
      )}
    </section>
  );
}
