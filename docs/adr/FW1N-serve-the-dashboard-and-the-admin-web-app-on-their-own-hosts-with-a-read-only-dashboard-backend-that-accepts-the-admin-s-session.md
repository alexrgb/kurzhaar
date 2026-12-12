---
id: ADR-FW1N
type: adr
status: accepted
links:
  refines:
    - ADR-4GM5
    - ADR-XET8
    - ADR-KHRB
    - ADR-S22Y
    - ADR-5F8M
---
# ADR-FW1N: Serve the dashboard and the admin web app on their own hosts, with a read-only dashboard backend that accepts the admin's session

## Context

Platform 0.2.0 collects events and serves statistics through the public API, but a person can only see them with `curl`, and sites, keys and users are managed the same way. ADR-4GM5 decides there are two TypeScript applications, an admin panel and a dashboard, each with a NestJS backend and a Next.js frontend. ADR-XET8 gives the dashboard its own ClickHouse database, ADR-S22Y makes it use the shared SQL templates, and ADR-KHRB gives its backend its own OpenAPI document. The admin backend exists; `apps/dashboard` and `apps/admin/web` hold only a README.

What is open: what the first screens are, how a browser reaches two frontends and two backends, how the dashboard knows who is signed in, and how many new processes a self-hosted installation has to run.

One fact of the current code matters: the admin backend sets the access cookie with `Path=/admin`, so a browser would not send it to a dashboard backend.

## Decision

### Four hosts for people, one entry point

A new image, `kurzhaar-web`, is the only entry point for people. It is a [Caddy](https://caddyserver.com) server that holds both frontends as static files and forwards the two API hosts to their backends. ADR-EPS8 sets the domain and how the names are reached; the parts that belong to this record are:

| Host | What it is | Goes to |
| --- | --- | --- |
| `app.<domain>` | the dashboard web app | static files |
| `app-api.<domain>` | the dashboard API, under `/dashboard/v1` | dashboard backend |
| `admin.<domain>` | the admin web app | static files |
| `admin-api.<domain>` | the admin API, under `/admin/v1` (the contract of ADR-5F8M, unchanged) | admin backend |

Both frontends are Next.js built as a static export, so no Node server runs for them. The pages load nothing from other hosts: no fonts, scripts or analytics from a third party.

Because a page and its API are on different hosts, the browser makes cross-origin requests with cookies. Each API host answers CORS only for the exact origins of the two web apps, with credentials, and the existing `x-kurzhaar-csrf` header is still required on writes. No wildcard origin is ever allowed.

The collector and the public API are not people's hosts; ADR-EPS8 gives them their own names.

### Dashboard backend

`apps/dashboard/api` is a NestJS service on Node 24, shipped as `kurzhaar-dashboard-api`. It is stateless and writes nothing:

- ClickHouse: the `kurzhaar_dashboard` database only, with an account that can only `SELECT` from it.
- Postgres: a login in a new role, `kurzhaar_dashboard`, that can read the view `service_sites` and nothing else. It cannot read API key hashes or users.

Its API under `/dashboard/v1` offers the sites and the same reports as the public API, with the same names, parameters and limits: summary, time series, pages, entry pages, exit pages, referrers and countries. It adds one thing the screens need: the time of the newest stored event of a site, so the dashboard can show how fresh its numbers are (ADR-XET8).

It runs the query files of `schema/templates/queries` with ClickHouse query parameters and defines no metric of its own. The golden datasets are checked through its HTTP API too, which is what keeps its numbers equal to the public API's (RISK-KA8M). Its contract is generated into `contracts/openapi/dashboard-api.json`.

### Sign-in and moving between the apps

There is one sign-in, the admin's, and one token for both apps. The dashboard has no users and no passwords.

- Either web app signs in through `admin-api.<domain>/admin/v1/auth/sign-in` and renews through `/refresh`.
- The access cookie (`kz_access`) is shared by both apps: `Domain=.<domain>`, `Path=/`, and still `HttpOnly`, `Secure` and `SameSite=Strict`. The apps are on the same site, so `Strict` still sends it. The refresh cookie stays host-only on `admin-api.<domain>` with its narrow path, so it never goes anywhere else.
- Every backend and web app verifies the same token. The dashboard backend uses the **public** key only (`KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY`), so it cannot create sessions; a new admin command prints the public key.
- What the token allows depends on its role claim. The dashboard accepts every role: `viewer` and up see every site (per-site permissions come later). The admin part, the admin web app and the management routes of the admin API, accepts only `admin` and `owner`. A `viewer` has a valid token that the admin part answers with 403, and any admin code that differs from this is changed to match.
- The dashboard shows a link to the admin app, and the admin app a link back, only to a user whose role allows it. The link is a convenience; the backend decides.
- A disabled user keeps access until the token expires, at most 15 minutes.
- The shared cookie is also sent to every other host of the domain. The edge removes the `Cookie` header from requests it forwards to the collector and the public API (ADR-EPS8), so neither ever sees it.

### First screens

Delivered in this order, each usable on its own:

1. **Dashboard** (`app.<domain>`): sign in, choose a site and a period (today, 7 days, 30 days, or two dates), see the totals, a chart over time, and the top pages, entry pages, exit pages, referrers and countries, with the freshness of the data. Dates are UTC and the screen says so.
2. **Admin web app** (`admin.<domain>`): sites and their site keys, API keys (the new key shown once), and users. It uses only the admin API that exists today and shows each role only what it may do.

The interface is in English.

Not in this slice: filters, devices, browsers and campaigns (they need new rollups first), realtime view, export, public or shared dashboards, per-site permissions, time zones.

## Alternatives rejected

- **The dashboard frontend calls the public API with an API key.** No second backend would be needed, but ADR-12D0 keeps keys out of browsers, and dashboard queries would load the database that ADR-XET8 reserves for API clients.
- **One backend for admin and dashboard.** One process less, but ADR-4GM5 and ADR-KHRB separate them, and the part that only draws charts would hold the right to change users and keys.
- **Next.js with a server (server rendering).** Two more Node processes on every installation, for pages that are all behind a sign-in and gain nothing from being rendered on the server.
- **Both apps and both APIs on one host, split by path.** The first version of this record. One name, host-only cookies and no CORS, but the apps could never be moved apart, and every address mixes two applications. Replaced by separate hosts, at the price of CORS and a cookie shared across the domain.
- **The dashboard backend asks the admin backend about every request.** A disabled user would lose access at once, but the dashboard would stop whenever the admin is down.

## Consequences

- A person can see their statistics and manage the installation in a browser, with one sign-in.
- An installation runs two more containers, `kurzhaar-web` and `kurzhaar-dashboard-api`, and releases publish two more images.
- Operators set one more secret-free setting, the session public key, and a password for each of the two new database logins.
- The access cookie is shared by every host of the domain and is stripped at the edge before the collector and the public API. CORS is now needed and is limited to two exact origins.
- Moving between the dashboard and the admin needs no second sign-in.
- Statistics are now served by two services; the golden datasets are what keep them equal.
- Static frontends cannot render on the server; if a page ever has to be public and indexable, it needs a new decision.
