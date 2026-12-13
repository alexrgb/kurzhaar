// spec: REQ-WEB-BP8X
'use client';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Dashboard } from '../components/Dashboard.tsx';
import { SignIn } from '../components/SignIn.tsx';
import { createApi, siblingOrigin } from '../lib/api.ts';
import type { Me } from '../lib/types.ts';

type State = { state: 'checking' } | { state: 'signed-out' } | { state: 'failed' } | { state: 'in'; me: Me };

export default function Page() {
  const origins = useMemo(() => {
    if (typeof window === 'undefined') return undefined;
    return {
      app: siblingOrigin(window.location, 'app-api'),
      admin: siblingOrigin(window.location, 'admin-api'),
      adminWeb: siblingOrigin(window.location, 'admin'),
    };
  }, []);
  const api = useMemo(() => (origins ? createApi(origins) : undefined), [origins]);
  const [state, setState] = useState<State>({ state: 'checking' });

  const check = useCallback(() => {
    if (!api) return;
    setState({ state: 'checking' });
    api.me().then((me) => setState(me ? { state: 'in', me } : { state: 'signed-out' }), () => setState({ state: 'failed' }));
  }, [api]);

  useEffect(check, [check]);

  if (!api || !origins || state.state === 'checking') return <main className="muted">Loading…</main>;
  if (state.state === 'failed') return <main><p role="alert" className="error">The server cannot be reached. <button onClick={check}>Try again</button></p></main>;
  if (state.state === 'signed-out') return <SignIn api={api} onDone={check} />;
  return <Dashboard api={api} me={state.me} adminUrl={origins.adminWeb} onSignedOut={() => setState({ state: 'signed-out' })} />;
}
