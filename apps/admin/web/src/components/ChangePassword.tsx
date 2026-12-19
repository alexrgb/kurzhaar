// spec: REQ-WEB-4A00
'use client';
import { useState } from 'react';
import type { Api } from '../lib/api.ts';
import { MIN_PASSWORD_LENGTH, passwordProblem } from '../lib/rules.ts';
import { useAction } from './hooks.ts';

export function ChangePassword({ api, onSignedOut }: { api: Api; onSignedOut: () => void }) {
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [repeat, setRepeat] = useState('');
  const [problem, setProblem] = useState<string>();
  const [done, setDone] = useState(false);
  const act = useAction(onSignedOut);

  function submit(e: React.FormEvent) {
    e.preventDefault();
    setDone(false);
    const p = passwordProblem(current, next, repeat);
    setProblem(p);
    if (p) return;
    void act.run(() => api.changePassword(current, next), () => {
      setCurrent('');
      setNext('');
      setRepeat('');
      setDone(true);
    });
  }

  return (
    <form className="card stack" onSubmit={submit}>
      <h2>Change password</h2>
      <label>Current password<input type="password" autoComplete="current-password" required value={current} onChange={(e) => setCurrent(e.target.value)} /></label>
      <label>New password ({MIN_PASSWORD_LENGTH} characters or more)<input type="password" autoComplete="new-password" required value={next} onChange={(e) => setNext(e.target.value)} /></label>
      <label>New password again<input type="password" autoComplete="new-password" required value={repeat} onChange={(e) => setRepeat(e.target.value)} /></label>
      {(problem || act.error) && <p role="alert" className="error">{problem ?? act.error}</p>}
      {done && <p role="status">Password changed. Your other sessions were signed out.</p>}
      <div><button className="primary" disabled={act.busy}>Change password</button></div>
    </form>
  );
}
