import type { Metadata } from 'next';
import type { ReactNode } from 'react';
import '@kurzhaar/web-shared/base.css';
import './globals.css';

export const metadata: Metadata = { title: 'Kurzhaar', description: 'Privacy-first web analytics', robots: { index: false } };

export default function Layout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
