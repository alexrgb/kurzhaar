// spec: REQ-WEB-BP8X
'use client';
import { SignIn } from '@kurzhaar/web-shared/SignIn';
import { createSession, siblingOrigin, type Me } from '@kurzhaar/web-shared/session';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Admin } from '../components/Admin.tsx';
import { createApi } from '../lib/api.ts';

type State = { state: 'checking' } | { state: 'signed-out' } | { state: 'failed' } | { state: 'in'; me: Me };

export default function Page() {
  const app = useMemo(() => {
    if (typeof window === 'undefined') return undefined;
    const adminApi = siblingOrigin(window.location, 'admin-api');
    const session = createSession(adminApi);
    return { session, api: createApi(adminApi, session), dashboard: siblingOrigin(window.location, 'app') };
  }, []);
  const [state, setState] = useState<State>({ state: 'checking' });

  const check = useCallback(() => {
    if (!app) return;
    setState({ state: 'checking' });
    app.session.me().then((me) => setState(me ? { state: 'in', me } : { state: 'signed-out' }), () => setState({ state: 'failed' }));
  }, [app]);

  useEffect(check, [check]);
  const signedOut = useCallback(() => setState({ state: 'signed-out' }), []);

  if (!app || state.state === 'checking') return <main className="muted">Loading…</main>;
  if (state.state === 'failed') return <main><p role="alert" className="error">The server cannot be reached. <button onClick={check}>Try again</button></p></main>;
  if (state.state === 'signed-out') return <SignIn session={app.session} onDone={check} />;
  return <Admin api={app.api} session={app.session} me={state.me} dashboardUrl={app.dashboard} onSignedOut={signedOut} />;
}
