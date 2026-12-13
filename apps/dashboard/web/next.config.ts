import type { NextConfig } from 'next';

// Static files only (ADR-FW1N): the web edge serves them, no Node server runs for the dashboard.
const config: NextConfig = {
  output: 'export',
  images: { unoptimized: true },
  reactStrictMode: true,
  transpilePackages: ['@kurzhaar/web-shared'],
};

export default config;
