import type { Metadata } from 'next';
import type { ReactNode } from 'react';
import '@kurzhaar/web-shared/base.css';

export const metadata: Metadata = { title: 'Kurzhaar admin', description: 'Sites, keys and users', robots: { index: false } };

export default function Layout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
