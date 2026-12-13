// spec: REQ-WEB-BP8X
'use client';
import { useState } from 'react';
import type { Session } from './session.ts';

export function SignIn({ session, onDone }: { session: Session; onDone: () => void }) {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [message, setMessage] = useState<string>();
  const [busy, setBusy] = useState(false);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setMessage(undefined);
    try {
      const result = await session.signIn(email, password);
      if (result === 'ok') return onDone();
      setMessage(result === 'throttled' ? 'Too many attempts. Wait a minute and try again.' : 'The email or the password is wrong.');
    } catch {
      setMessage('The server cannot be reached.');
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="card signin" onSubmit={submit}>
      <h2>Sign in to Kurzhaar</h2>
      <label>Email<input type="email" autoComplete="username" required value={email} onChange={(e) => setEmail(e.target.value)} /></label>
      <label>Password<input type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} /></label>
      {message && <div role="alert" className="error">{message}</div>}
      <button className="primary" disabled={busy}>Sign in</button>
    </form>
  );
}
