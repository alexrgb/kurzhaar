// spec: REQ-WEB-GM5B, REQ-WEB-4A00
'use client';
import type { Me, Session } from '@kurzhaar/web-shared/session';
import { useState } from 'react';
import type { Api } from '../lib/api.ts';
import { sectionsFor, type Section } from '../lib/rules.ts';
import { ApiKeys } from './ApiKeys.tsx';
import { ChangePassword } from './ChangePassword.tsx';
import { Sites } from './Sites.tsx';
import { Users } from './Users.tsx';

const TITLES: Record<Section | 'account', string> = { sites: 'Sites', 'api-keys': 'API keys', users: 'Users', account: 'Change password' };

export function Admin({ api, session, me, dashboardUrl, onSignedOut }: { api: Api; session: Session; me: Me; dashboardUrl: string; onSignedOut: () => void }) {
  const sections = sectionsFor(me.role);
  const [section, setSection] = useState<Section | 'account'>(sections[0] ?? 'account');

  async function signOut() {
    await session.signOut();
    onSignedOut();
  }

  return (
    <>
      <header className="bar">
        <span className="brand">Kurzhaar admin</span>
        <nav>
          <a href={dashboardUrl}>Dashboard</a>
          <span>{me.email} ({me.role})</span>
          <button onClick={signOut}>Sign out</button>
        </nav>
      </header>
      <main>
        {sections.length === 0 && <p className="card">Your role ({me.role}) has no access to the admin. Open the <a href={dashboardUrl}>dashboard</a> to see statistics.</p>}
        <div className="controls" role="tablist">
          {[...sections, 'account' as const].map((s) => <button key={s} role="tab" aria-pressed={s === section} aria-selected={s === section} onClick={() => setSection(s)}>{TITLES[s]}</button>)}
        </div>
        {section === 'sites' && <Sites api={api} onSignedOut={onSignedOut} />}
        {section === 'api-keys' && <ApiKeys api={api} onSignedOut={onSignedOut} />}
        {section === 'users' && <Users api={api} meId={me.id} onSignedOut={onSignedOut} />}
        {section === 'account' && <ChangePassword api={api} onSignedOut={onSignedOut} />}
      </main>
    </>
  );
}
