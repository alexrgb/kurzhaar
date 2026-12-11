---
id: ADR-EPS8
type: adr
status: proposed
links:
  refines:
    - ADR-FW1N
    - ADR-F28M
    - ADR-131K
---
# ADR-EPS8: Give each installation one domain with app, collect and api hosts, local development on localhost subdomains, and DNS records managed by Terraform

## Context

ADR-FW1N puts both web apps behind one address, `kurzhaar-web`, and leaves the collector and the public API on their own ports. That is enough for a laptop. A real installation needs names: the tracker script on a customer's site has to call a collector URL, ADR-F28M wants that URL to be first-party and configurable, and people need an address they can type and a certificate that matches it.

Three open points: which host names an installation has, how a developer gets the same names without owning a domain or touching DNS, and how the production DNS records are created without clicking in a provider's console.

The project has no domain yet, so nothing here may name a real one.

## Decision

### One domain, three hosts

An installation is configured with one setting, `KURZHAAR_DOMAIN`. Three host names are derived from it:

| Host | Who uses it | Goes to |
| --- | --- | --- |
| `app.<domain>` | people in a browser | the web apps and their APIs, as in ADR-FW1N |
| `collect.<domain>` | trackers on customer sites | the collector |
| `api.<domain>` | scripts and integrations with an API key | the public API |

The bare `<domain>` is left free for the operator's own site; Kurzhaar does not serve it.

`kurzhaar-web` is the only container that listens on the public network. It chooses by host name first and by path second, so the ADR-FW1N path table applies unchanged on `app.<domain>`. The collector and the public API stay reachable on their own loopback ports for health checks and for operators who put their own proxy in front.

Separate hosts, not paths on one host, because the three clients differ. The collector is called cross-origin from other people's sites and must not share a cookie jar with the admin. The session cookies carry no `Domain` attribute, so the browser sends them to `app.<domain>` only, never to `collect.` or `api.`.

The edge adds `X-Forwarded-For`. The collector and the public API already read it only from `TRUSTED_PROXIES`; compose sets that to the compose network so the real client address is seen, and nowhere else.

### Local development

The default is `KURZHAAR_DOMAIN=kurzhaar.localhost`, so a developer opens:

- `http://app.kurzhaar.localhost:8000`
- `http://collect.kurzhaar.localhost:8000`
- `http://api.kurzhaar.localhost:8000`

Names under `.localhost` resolve to the local machine in browsers and in current `curl` without any DNS, hosts-file edit or network. Nothing is installed.

- Local HTTP is the default. Chrome and Firefox accept `Secure` cookies on `localhost` names over HTTP; Safari does not.
- For Safari, or to test the real HTTPS path, `KURZHAAR_TLS=internal` makes Caddy issue certificates from its own local authority on `https://*.kurzhaar.localhost:8443`; the developer trusts that authority once. A short script prints the root certificate and the command to trust it.
- Tools that do not resolve `.localhost` (some resolvers on macOS and in containers) use an explicit address: `curl --resolve` or a `Host` header. The compose smoke test does the latter, so it needs no name resolution at all.
- Everything runs in Docker through the existing compose file. The only additions are the `kurzhaar-web` routes and the `KURZHAAR_DOMAIN` and `KURZHAAR_TLS` variables in `.env.example`.

### Production

For a real domain the operator sets `KURZHAAR_DOMAIN=example.org`, `BIND_ADDRESS=0.0.0.0`, and opens ports 80 and 443. `kurzhaar-web` obtains and renews a Let's Encrypt certificate for each of the three hosts by itself (HTTP-01), so no certificate is stored in the repository or provided by hand. Compose publishes 80 and 443 only when a real domain is set.

### DNS records with Terraform

`deploy/terraform/dns` is a small Terraform module that creates the records of one installation:

- `A` and, when given, `AAAA` for `app`, `collect` and `api`, all pointing to the server address;
- one `CAA` record that allows only Let's Encrypt to issue certificates.

Its inputs are `domain`, `server_ipv4` and an optional `server_ipv6`. It creates no server: the operator provides the machine and runs compose on it, which keeps the project independent of any cloud. The first provider is Cloudflare, with records set to DNS only (not proxied). A proxy would terminate TLS at a third party and show it every visitor's address and every tracked request, which a privacy-first platform should not do by default, and it would stand between Caddy and the HTTP-01 challenge. Another DNS provider is a second small module with the same inputs.

Rules for the module:

- The provider token comes only from the environment (`CLOUDFLARE_API_TOKEN`), never from a file, a variable default or a state file, and is not printed in logs or plan output.
- No Terraform state is committed. The operator chooses the backend; the module declares none.
- Terraform runs in Docker, from a pinned `hashicorp/terraform` image, so the machine needs only Docker: `docker run ... hashicorp/terraform:<version> -chdir=/work plan`. The README gives the exact command.
- CI runs `terraform fmt -check` and `terraform validate` in the same image, without a provider token and without ever applying.
- The module is part of the repository, versioned with the platform, and listed in the release notes' Operator action when it changes.

## Alternatives rejected

- **Paths on one host for all three services.** A single name to secure, but the collector would share an origin and a cookie jar with the admin, and the tracker URL could never be separated from the admin address later.
- **A public domain pointing to `127.0.0.1` for local development.** Gives real certificates, but needs a domain the project does not have, depends on the internet, and ties every developer's laptop to someone's DNS zone.
- **`.local`, `.test` or names in `/etc/hosts`.** `.local` collides with multicast DNS; the others need every developer to edit a system file.
- **Terraform that also creates the server.** One command for everything, but it forces a cloud choice and a state with machine credentials on a project that is meant to run on any Docker host.
- **Proxying the hosts through the DNS provider.** Free DDoS shielding and certificates, at the price of a third party seeing all traffic.
- **A wildcard certificate.** Needs a DNS-01 challenge and a provider token on the server; three exact names need nothing.

## Consequences

- Operators have one domain setting instead of several URLs, and a tracker snippet can point at `collect.<domain>`.
- The default local setup needs no configuration, and the same compose file serves a developer and an installation.
- Safari users and anyone testing TLS must trust a local authority once.
- A production installation needs ports 80 and 443 reachable from the internet and three DNS records before certificates can be issued; until then the hosts answer only on the loopback ports.
- Terraform becomes a documented, validated part of the repository but is never run by CI against a real account.
- Cloudflare is the only DNS provider at first; its records are unproxied by default, and anyone who proxies them accepts the privacy cost.
