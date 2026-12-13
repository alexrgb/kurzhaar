// spec: REQ-WEB-BP8X
'use client';
import { SignIn } from '@kurzhaar/web-shared/SignIn';
import { createSession, siblingOrigin, type Me } from '@kurzhaar/web-shared/session';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Dashboard } from '../components/Dashboard.tsx';
import { createApi } from '../lib/api.ts';

type State = { state: 'checking' } | { state: 'signed-out' } | { state: 'failed' } | { state: 'in'; me: Me };

export default function Page() {
  const app = useMemo(() => {
    if (typeof window === 'undefined') return undefined;
    const session = createSession(siblingOrigin(window.location, 'admin-api'));
    return { session, api: createApi(siblingOrigin(window.location, 'app-api'), session), adminWeb: siblingOrigin(window.location, 'admin') };
  }, []);
  const [state, setState] = useState<State>({ state: 'checking' });

  const check = useCallback(() => {
    if (!app) return;
    setState({ state: 'checking' });
    app.session.me().then((me) => setState(me ? { state: 'in', me } : { state: 'signed-out' }), () => setState({ state: 'failed' }));
  }, [app]);

  useEffect(check, [check]);

  if (!app || state.state === 'checking') return <main className="muted">Loading…</main>;
  if (state.state === 'failed') return <main><p role="alert" className="error">The server cannot be reached. <button onClick={check}>Try again</button></p></main>;
  if (state.state === 'signed-out') return <SignIn session={app.session} onDone={check} />;
  return <Dashboard api={app.api} session={app.session} me={state.me} adminUrl={app.adminWeb} onSignedOut={() => setState({ state: 'signed-out' })} />;
}
