---
id: ADR-EPS8
type: adr
status: proposed
links:
  refines:
    - ADR-FW1N
    - ADR-F28M
    - ADR-131K
    - ADR-5F8M
---
# ADR-EPS8: Give each installation one domain with app, collect and api hosts, local development on localhost subdomains, and DNS records managed by Terraform

## Context

ADR-FW1N puts the dashboard, its API, the admin and its API on four hosts behind `kurzhaar-web`, and leaves the collector and the public API on their own ports. That is enough for a laptop. A real installation needs names: the tracker script on a customer's site has to call a collector URL, ADR-F28M wants that URL to be first-party and configurable, and people need an address they can type and a certificate that matches it.

Three open points: which host names an installation has, how a developer gets the same names without owning a domain or touching DNS, and how the production DNS records are created without clicking in a provider's console.

The project has no domain yet, so nothing here may name a real one.

## Decision

### One domain, six hosts

An installation is configured with one setting, `KURZHAAR_DOMAIN`. Six host names are derived from it:

| Host | Who uses it | Goes to |
| --- | --- | --- |
| `app.<domain>` | people: the dashboard | dashboard web app |
| `app-api.<domain>` | the dashboard web app | dashboard backend |
| `admin.<domain>` | people: the admin | admin web app |
| `admin-api.<domain>` | the admin web app and the dashboard's sign-in | admin backend |
| `collect.<domain>` | trackers on customer sites | collector |
| `api.<domain>` | scripts and integrations with an API key | public API |

`api.` is the public API, the one that integrations call with an API key; the dashboard's own backend is `app-api.`, next to `admin-api.`. The bare `<domain>` is left free for the operator's own site; Kurzhaar does not serve it.

`kurzhaar-web` is the only container that listens on the public network. It chooses by host name alone; there is no path routing between applications. The collector, the public API and the two backends also stay reachable on their own loopback ports for health checks and for operators who put their own proxy in front.

The people's hosts share one session cookie (ADR-FW1N), so they are one site. The collector is called cross-origin from other people's sites and must never receive that cookie, so for `collect.` and `api.` the edge removes the `Cookie` header before forwarding.

The edge adds `X-Forwarded-For`. The collector and the public API already read it only from `TRUSTED_PROXIES`; compose sets that to the compose network so the real client address is seen, and nowhere else.

### Local development

Local and production use the same setup, driven by environment variables, with no port numbers in any address. In `.env` a developer sets nothing, or only:

| Variable | Default | Meaning |
| --- | --- | --- |
| `KURZHAAR_DOMAIN` | `kurzhaar.localhost` | the domain each host are made from |
| `KURZHAAR_TLS` | `off` | `off` (HTTP), `internal` (certificates from Caddy's own local authority), or `acme` (Let's Encrypt) |
| `BIND_ADDRESS` | `127.0.0.1` | the address ports 80 and 443 are published on |

`kurzhaar-web` always publishes ports 80 and 443, so with the defaults a developer opens:

- `http://app.kurzhaar.localhost` (dashboard)
- `http://admin.kurzhaar.localhost` (admin)
- `http://app-api.kurzhaar.localhost` and `http://admin-api.kurzhaar.localhost` (their APIs)
- `http://collect.kurzhaar.localhost` and `http://api.kurzhaar.localhost`

Names under `.localhost` resolve to the local machine in browsers and in current `curl` without any DNS, hosts-file edit or network. Nothing is installed. Docker Desktop and Linux Docker both allow publishing 80 and 443 on the loopback address. If another program holds one of them, the developer sets `KURZHAAR_HTTP_PORT` or `KURZHAAR_HTTPS_PORT` and the addresses then carry that port; this is the only case with a port number.

- Local HTTP is the default. Chrome and Firefox accept `Secure` cookies on `localhost` names over HTTP; Safari does not.
- For Safari, or to test the real HTTPS path, `KURZHAAR_TLS=internal` serves `https://app.kurzhaar.localhost` and the others with certificates from Caddy's local authority; the developer trusts that authority once. A short script prints the root certificate and the command to trust it.
- Tools that do not resolve `.localhost` (some resolvers on macOS and in containers) use an explicit address: `curl --resolve` or a `Host` header. The compose smoke test does the latter, so it needs no name resolution at all.
- Everything runs in Docker through the existing compose file. The additions are the `kurzhaar-web` routes and the variables above in `.env.example`.

### Production

The same variables, with real values: `KURZHAAR_DOMAIN=example.org`, `KURZHAAR_TLS=acme`, `BIND_ADDRESS=0.0.0.0`, and ports 80 and 443 open. `kurzhaar-web` obtains and renews a Let's Encrypt certificate for each of each host by itself (HTTP-01), so no certificate is stored in the repository or provided by hand. The Compose file is the same as for a laptop.

### DNS records with Terraform

`deploy/terraform/dns` is a small Terraform module that creates the records of one installation:

- `A` and, when given, `AAAA` for the six hosts, all pointing to the server address;
- one `CAA` record that allows only Let's Encrypt to issue certificates.

Its inputs are `domain`, `server_ipv4` and an optional `server_ipv6`. It creates no server: the operator provides the machine and runs compose on it, which keeps the project independent of any cloud. The first provider is Cloudflare, with records set to DNS only (not proxied). A proxy would terminate TLS at a third party and show it every visitor's address and every tracked request, which a privacy-first platform should not do by default, and it would stand between Caddy and the HTTP-01 challenge. Another DNS provider is a second small module with the same inputs.

Rules for the module:

- The provider token comes only from the environment (`CLOUDFLARE_API_TOKEN`), never from a file, a variable default or a state file, and is not printed in logs or plan output.
- No Terraform state is committed. The operator chooses the backend; the module declares none.
- Terraform runs in Docker, from a pinned `hashicorp/terraform` image, so the machine needs only Docker: `docker run ... hashicorp/terraform:<version> -chdir=/work plan`. The README gives the exact command.
- CI runs `terraform fmt -check` and `terraform validate` in the same image, without a provider token and without ever applying.
- The module is part of the repository, versioned with the platform, and listed in the release notes' Operator action when it changes.

## Alternatives rejected

- **Paths on one host for every service.** A single name to secure, but the collector would share an origin and a cookie jar with the admin, and the tracker URL could never be separated from the admin address later.
- **A public domain pointing to `127.0.0.1` for local development.** Gives real certificates, but needs a domain the project does not have, depends on the internet, and ties every developer's laptop to someone's DNS zone.
- **`.local`, `.test` or names in `/etc/hosts`.** `.local` collides with multicast DNS; the others need every developer to edit a system file.
- **Terraform that also creates the server.** One command for everything, but it forces a cloud choice and a state with machine credentials on a project that is meant to run on any Docker host.
- **Proxying the hosts through the DNS provider.** Free DDoS shielding and certificates, at the price of a third party seeing all traffic.
- **A wildcard certificate.** Needs a DNS-01 challenge and a provider token on the server; six exact names need nothing.

## Consequences

- Operators have one domain setting instead of several URLs, and a tracker snippet can point at `collect.<domain>`.
- Six names to certify and six DNS records instead of three; a wildcard is not used.
- The session cookie is valid on every host of the domain, which is why the edge strips it from the two machine-facing hosts.
- The default local setup needs no configuration and no port numbers, but ports 80 and 443 on the loopback address must be free, and the same compose file serves a developer and an installation.
- Safari users and anyone testing TLS must trust a local authority once.
- A production installation needs ports 80 and 443 reachable from the internet and six DNS records before certificates can be issued; until then the hosts are not reachable from outside.
- Terraform becomes a documented, validated part of the repository but is never run by CI against a real account.
- Cloudflare is the only DNS provider at first; its records are unproxied by default, and anyone who proxies them accepts the privacy cost.
