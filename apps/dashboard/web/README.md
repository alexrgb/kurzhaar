# dashboard-web

The dashboard (ADR-FW1N): a Next.js app built as static files (`output: 'export'`) and served on `app.<domain>` by the web edge. No Node server runs for it.

- **Sign-in** goes to the admin backend (`admin-api.<domain>`); the session is the shared `kz_access` cookie, renewed once through `/admin/v1/auth/refresh` when a read answers 401. The hosts of the APIs are the host of the page with `app.` replaced, so the build has no settings.
- **Data** comes from `app-api.<domain>/dashboard/v1` (contract: `contracts/openapi/dashboard-api.json`). Nothing is computed here: the numbers are those of the API, in UTC.
- **Screen** (REQ-WEB-NC60): site and period (kept in the address), totals, chart, top lists, freshness; a failed report says so and offers to retry, and the numbers of another site or period are never shown as current.
- **Logic** is in `src/lib` without React (periods, formats, chart geometry, API client) and is tested with `node --test`.

```
pnpm --filter @kurzhaar/dashboard-web test
pnpm --filter @kurzhaar/dashboard-web build   # writes out/
```
