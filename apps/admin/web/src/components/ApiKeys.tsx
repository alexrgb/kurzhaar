// spec: REQ-WEB-GM5B
'use client';
import { useState } from 'react';
import type { Api } from '../lib/api.ts';
import { keyState, parseExpiry } from '../lib/rules.ts';
import { SCOPES, type CreatedApiKey, type Scope } from '../lib/types.ts';
import { useAction, useLoad } from './hooks.ts';

export function ApiKeys({ api, onSignedOut }: { api: Api; onSignedOut: () => void }) {
  const [keys, reload] = useLoad(() => api.apiKeys(), onSignedOut);
  const [sites] = useLoad(() => api.sites(), onSignedOut);
  const [name, setName] = useState('');
  const [scopes, setScopes] = useState<Scope[]>(['read:stats']);
  const [siteIds, setSiteIds] = useState<string[]>([]);
  const [expiry, setExpiry] = useState('');
  const [problem, setProblem] = useState<string>();
  const [created, setCreated] = useState<CreatedApiKey>();
  const act = useAction(onSignedOut);

  const toggle = <T,>(list: T[], v: T, on: boolean) => (on ? [...list, v] : list.filter((x) => x !== v));

  function submit(e: React.FormEvent) {
    e.preventDefault();
    const expiresAt = parseExpiry(expiry, Date.now());
    if (expiresAt === null) return setProblem('The expiry must be a date and time in the future (UTC).');
    if (scopes.length === 0) return setProblem('Choose at least one scope.');
    setProblem(undefined);
    void act.run(
      async () => setCreated(await api.createApiKey({ name: name.trim(), scopes, siteIds, ...(expiresAt ? { expiresAt } : {}) })),
      () => { setName(''); setExpiry(''); setSiteIds([]); reload(); },
    );
  }

  return (
    <div className="stack">
      {created && (
        <section className="card notice stack" role="status">
          <strong>Copy the key now: it is shown only once.</strong>
          <code>{created.key}</code>
          <div><button onClick={() => void navigator.clipboard?.writeText(created.key)}>Copy</button> <button onClick={() => setCreated(undefined)}>I have saved it</button></div>
        </section>
      )}
      <form className="card stack" onSubmit={submit}>
        <h2>New API key</h2>
        <div className="controls">
          <label>Name<input required maxLength={200} value={name} onChange={(e) => setName(e.target.value)} /></label>
          <label>Expires (UTC, optional)<input type="datetime-local" value={expiry} onChange={(e) => setExpiry(e.target.value)} /></label>
        </div>
        <fieldset>
          <legend className="muted">Scopes</legend>
          {SCOPES.map((s) => <label key={s}><span><input type="checkbox" checked={scopes.includes(s)} onChange={(e) => setScopes(toggle(scopes, s, e.target.checked))} /> {s}</span></label>)}
        </fieldset>
        <fieldset>
          <legend className="muted">Sites (none chosen means every site)</legend>
          {sites.state === 'ready' && sites.value.map((s) => <label key={s.id}><span><input type="checkbox" checked={siteIds.includes(s.id)} onChange={(e) => setSiteIds(toggle(siteIds, s.id, e.target.checked))} /> {s.name}</span></label>)}
        </fieldset>
        <div><button className="primary" disabled={act.busy || name.trim() === ''}>Create key</button></div>
        {(problem ?? act.error) && <p role="alert" className="error">{problem ?? act.error}</p>}
      </form>
      {keys.state === 'loading' && <p className="muted">Loading…</p>}
      {keys.state === 'failed' && <p role="alert" className="error">{keys.message} <button onClick={reload}>Try again</button></p>}
      {keys.state === 'ready' && (
        <section className="card">
          <h2>API keys</h2>
          {keys.value.length === 0 ? <p className="muted">No API keys yet.</p> : (
            <table>
              <thead><tr><th>Name</th><th>Key</th><th>Scopes</th><th>Sites</th><th>State</th><th /></tr></thead>
              <tbody>
                {keys.value.map((k) => {
                  const state = keyState(k, Date.now());
                  return (
                    <tr key={k.id}>
                      <td>{k.name}</td>
                      <td><code>{k.prefix}…</code></td>
                      <td>{k.scopes.join(', ')}</td>
                      <td>{k.siteIds.length === 0 ? 'all' : k.siteIds.join(', ')}</td>
                      <td><span className={state === 'active' ? 'badge' : 'badge off'}>{state}</span>{k.expiresAt && state === 'active' && <div className="muted">until {k.expiresAt.slice(0, 16).replace('T', ' ')} UTC</div>}</td>
                      <td className="actions">{state !== 'revoked' && <button className="danger" disabled={act.busy} onClick={() => void act.run(() => api.revokeApiKey(k.id), reload)}>Revoke</button>}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </section>
      )}
    </div>
  );
}
