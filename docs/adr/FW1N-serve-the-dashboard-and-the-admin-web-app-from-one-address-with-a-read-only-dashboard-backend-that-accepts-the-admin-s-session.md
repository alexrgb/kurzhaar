---
id: ADR-FW1N
type: adr
status: proposed
links:
  refines:
    - ADR-4GM5
    - ADR-XET8
    - ADR-KHRB
    - ADR-S22Y
    - ADR-5F8M
---
# ADR-FW1N: Serve the dashboard and the admin web app from one address, with a read-only dashboard backend that accepts the admin's session

## Context

Platform 0.2.0 collects events and serves statistics through the public API, but a person can only see them with `curl`, and sites, keys and users are managed the same way. ADR-4GM5 decides there are two TypeScript applications, an admin panel and a dashboard, each with a NestJS backend and a Next.js frontend. ADR-XET8 gives the dashboard its own ClickHouse database, ADR-S22Y makes it use the shared SQL templates, and ADR-KHRB gives its backend its own OpenAPI document. The admin backend exists; `apps/dashboard` and `apps/admin/web` hold only a README.

What is open: what the first screens are, how a browser reaches two frontends and two backends, how the dashboard knows who is signed in, and how many new processes a self-hosted installation has to run.

One fact of the current code matters: the admin backend sets the access cookie with `Path=/admin`, so a browser would not send it to a dashboard backend.

## Decision

### One address

A new image, `kurzhaar-web`, is the single entry point for people. It is a [Caddy](https://caddyserver.com) server that holds both frontends as static files and forwards API requests:

| Path | Goes to |
| --- | --- |
| `/admin/v1/*` | admin backend |
| `/dashboard/v1/*` | dashboard backend |
| `/admin/*` | admin web app (static files) |
| `/*` | dashboard web app (static files) |

Both frontends are Next.js built as a static export, so no Node server runs for them. Everything is one origin, so the session cookies work as they are and no CORS is needed. The pages load nothing from other hosts: no fonts, scripts or analytics from a third party.

Compose publishes it on ports 80 and 443 of `127.0.0.1`; hosts and TLS are set by ADR-EPS8. When the operator gives it a domain name, Caddy obtains a certificate and serves HTTPS. The session cookies are `Secure`, so anywhere else than on the local machine the web apps need HTTPS.

The collector and the public API keep their own ports; routing them through this address is not part of this record.

### Dashboard backend

`apps/dashboard/api` is a NestJS service on Node 24, shipped as `kurzhaar-dashboard-api`. It is stateless and writes nothing:

- ClickHouse: the `kurzhaar_dashboard` database only, with an account that can only `SELECT` from it.
- Postgres: a login in a new role, `kurzhaar_dashboard`, that can read the view `service_sites` and nothing else. It cannot read API key hashes or users.

Its API under `/dashboard/v1` offers the sites and the same reports as the public API, with the same names, parameters and limits: summary, time series, pages, entry pages, exit pages, referrers and countries. It adds one thing the screens need: the time of the newest stored event of a site, so the dashboard can show how fresh its numbers are (ADR-XET8).

It runs the query files of `schema/templates/queries` with ClickHouse query parameters and defines no metric of its own. The golden datasets are checked through its HTTP API too, which is what keeps its numbers equal to the public API's (RISK-KA8M). Its contract is generated into `contracts/openapi/dashboard-api.json`.

### Sign-in

There is one sign-in, the admin's. The dashboard has no users and no passwords.

- The browser signs in through `/admin/v1/auth/sign-in` and renews the session through `/admin/v1/auth/refresh`, from either web app.
- The access cookie gets `Path=/`. The refresh cookie keeps its narrow path.
- The dashboard backend verifies the access token with the **public** key only (`KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY`), so it cannot create sessions. A new admin command prints the public key.
- Every signed-in user, `viewer` and up, sees every site. Per-site permissions come later.
- The dashboard backend does not ask whether the user was disabled since the token was issued, so a disabled user can read statistics until the token expires, at most 15 minutes.

### First screens

Delivered in this order, each usable on its own:

1. **Dashboard:** sign in, choose a site and a period (today, 7 days, 30 days, or two dates), see the totals, a chart over time, and the top pages, entry pages, exit pages, referrers and countries, with the freshness of the data. Dates are UTC and the screen says so.
2. **Admin web app:** sites and their site keys, API keys (the new key shown once), and users. It uses only the admin API that exists today and shows each role only what it may do.

The interface is in English.

Not in this slice: filters, devices, browsers and campaigns (they need new rollups first), realtime view, export, public or shared dashboards, per-site permissions, time zones.

## Alternatives rejected

- **The dashboard frontend calls the public API with an API key.** No second backend would be needed, but ADR-12D0 keeps keys out of browsers, and dashboard queries would load the database that ADR-XET8 reserves for API clients.
- **One backend for admin and dashboard.** One process less, but ADR-4GM5 and ADR-KHRB separate them, and the part that only draws charts would hold the right to change users and keys.
- **Next.js with a server (server rendering).** Two more Node processes on every installation, for pages that are all behind a sign-in and gain nothing from being rendered on the server.
- **Each application on its own port or host.** Needs CORS and looser cookies, and gives operators several addresses to secure.
- **The dashboard backend asks the admin backend about every request.** A disabled user would lose access at once, but the dashboard would stop whenever the admin is down.

## Consequences

- A person can see their statistics and manage the installation in a browser, at one address.
- An installation runs two more containers, `kurzhaar-web` and `kurzhaar-dashboard-api`, and releases publish two more images.
- Operators set one more secret-free setting, the session public key, and a password for each of the two new database logins.
- The access cookie is sent with every request to the address, not only to `/admin`. It stays `HttpOnly`, `Secure` and `SameSite=Strict`.
- Statistics are now served by two services; the golden datasets are what keep them equal.
- Static frontends cannot render on the server; if a page ever has to be public and indexable, it needs a new decision.
