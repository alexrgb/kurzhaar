// spec: REQ-WEB-GM5B
'use client';
import type { Me, Session } from '@kurzhaar/web-shared/session';
import { useState } from 'react';
import type { Api } from '../lib/api.ts';
import { sectionsFor, type Section } from '../lib/rules.ts';
import { ApiKeys } from './ApiKeys.tsx';
import { Sites } from './Sites.tsx';
import { Users } from './Users.tsx';

const TITLES: Record<Section, string> = { sites: 'Sites', 'api-keys': 'API keys', users: 'Users' };

export function Admin({ api, session, me, dashboardUrl, onSignedOut }: { api: Api; session: Session; me: Me; dashboardUrl: string; onSignedOut: () => void }) {
  const sections = sectionsFor(me.role);
  const [section, setSection] = useState<Section>(sections[0] ?? 'sites');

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
        {sections.length === 0 ? (
          <p className="card">Your role ({me.role}) has no access to the admin. Open the <a href={dashboardUrl}>dashboard</a> to see statistics.</p>
        ) : (
          <>
            <div className="controls" role="tablist">
              {sections.map((s) => <button key={s} role="tab" aria-pressed={s === section} aria-selected={s === section} onClick={() => setSection(s)}>{TITLES[s]}</button>)}
            </div>
            {section === 'sites' && <Sites api={api} onSignedOut={onSignedOut} />}
            {section === 'api-keys' && <ApiKeys api={api} onSignedOut={onSignedOut} />}
            {section === 'users' && <Users api={api} meId={me.id} onSignedOut={onSignedOut} />}
          </>
        )}
      </main>
    </>
  );
}
