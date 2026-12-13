// spec: REQ-WEB-GM5B
'use client';
import type { Role } from '@kurzhaar/web-shared/session';
import { useState } from 'react';
import type { Api } from '../lib/api.ts';
import { useAction, useLoad } from './hooks.ts';

const ROLES: Role[] = ['viewer', 'admin', 'owner'];

export function Users({ api, meId, onSignedOut }: { api: Api; meId: string; onSignedOut: () => void }) {
  const [users, reload] = useLoad(() => api.users(), onSignedOut);
  const [email, setEmail] = useState('');
  const [role, setRole] = useState<Role>('viewer');
  const [password, setPassword] = useState('');
  const act = useAction(onSignedOut);

  return (
    <div className="stack">
      <form className="card controls" onSubmit={(e) => { e.preventDefault(); void act.run(() => api.createUser(email.trim(), role, password), () => { setEmail(''); setPassword(''); reload(); }); }}>
        <label>Email<input type="email" required value={email} onChange={(e) => setEmail(e.target.value)} /></label>
        <label>Role<select value={role} onChange={(e) => setRole(e.target.value as Role)}>{ROLES.map((r) => <option key={r}>{r}</option>)}</select></label>
        <label>Password (12 characters or more)<input type="password" autoComplete="new-password" minLength={12} required value={password} onChange={(e) => setPassword(e.target.value)} /></label>
        <button className="primary" disabled={act.busy}>Add user</button>
      </form>
      {act.error && <p role="alert" className="error">{act.error}</p>}
      {users.state === 'loading' && <p className="muted">Loading…</p>}
      {users.state === 'failed' && <p role="alert" className="error">{users.message} <button onClick={reload}>Try again</button></p>}
      {users.state === 'ready' && (
        <section className="card">
          <h2>Users</h2>
          <table>
            <thead><tr><th>Email</th><th>Role</th><th>State</th><th /></tr></thead>
            <tbody>
              {users.value.map((u) => (
                <tr key={u.id}>
                  <td>{u.email}{u.id === meId && <span className="muted"> (you)</span>}</td>
                  <td>
                    <select aria-label={`Role of ${u.email}`} value={u.role} disabled={act.busy} onChange={(e) => void act.run(() => api.updateUser(u.id, { role: e.target.value as Role }), reload)}>
                      {ROLES.map((r) => <option key={r}>{r}</option>)}
                    </select>
                  </td>
                  <td>{u.disabled ? <span className="badge off">disabled</span> : <span className="badge">active</span>}</td>
                  <td className="actions"><button disabled={act.busy} onClick={() => void act.run(() => api.updateUser(u.id, { disabled: !u.disabled }), reload)}>{u.disabled ? 'Enable' : 'Disable'}</button></td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="muted">A disabled user is signed out within 15 minutes. The last owner cannot be demoted or disabled.</p>
        </section>
      )}
    </div>
  );
}
