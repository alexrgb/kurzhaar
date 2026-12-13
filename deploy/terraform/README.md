# DNS records with Terraform

`dns/` creates the DNS records of one Kurzhaar installation in Cloudflare (ADR-EPS8, REQ-RELEASE-3WHM): an `A` record (and an `AAAA` record when you give an IPv6 address) for each of the six hosts `app.`, `app-api.`, `admin.`, `admin-api.`, `collect.` and `api.` under your domain, all pointing to your server, and one `CAA` record that lets only Let's Encrypt issue certificates. The records are **not proxied**: a proxy would see every visitor and every tracked request, and would stand between Caddy and the certificate challenge.

It creates no server. Run the compose stack on a machine of your choice, with ports 80 and 443 reachable, `KURZHAAR_DOMAIN` set to the same domain and `KURZHAAR_TLS=acme`.

You need only Docker. Terraform runs from a pinned image, `hashicorp/terraform:1.17.3`.

## The token

Create a Cloudflare API token with the permissions **Zone: DNS: Edit** and **Zone: Zone: Read** for the one zone. Give it to Terraform **only through the environment** of your shell, and never write it in a file, in a `-var` or in this repository:

```bash
read -rs CLOUDFLARE_API_TOKEN && export CLOUDFLARE_API_TOKEN
```

## Plan and apply

The state of Terraform can hold your addresses and settings. Keep it outside the repository, in a folder you choose (here `~/kurzhaar-dns-state`); nothing here stores it for you, and it is never committed.

```bash
mkdir -p ~/kurzhaar-dns-state
```

Look at what would change:

```bash
docker run --rm -e CLOUDFLARE_API_TOKEN -v "$PWD/deploy/terraform/dns:/work" -v ~/kurzhaar-dns-state:/state -w /work hashicorp/terraform:1.17.3 init -input=false
```

```bash
docker run --rm -e CLOUDFLARE_API_TOKEN -v "$PWD/deploy/terraform/dns:/work" -v ~/kurzhaar-dns-state:/state -w /work hashicorp/terraform:1.17.3 plan -state=/state/terraform.tfstate -var domain=kurzhaar.example.org -var server_ipv4=203.0.113.10
```

When the plan is what you want, run the same command with `apply` in place of `plan`. `destroy` removes the records again.

## Inputs

| Input | Meaning |
| --- | --- |
| `domain` | The installation's domain, the same as `KURZHAAR_DOMAIN` (for example `kurzhaar.example.org`). |
| `server_ipv4` | The public IPv4 address of your server. |
| `server_ipv6` | Optional. The server's public IPv6 address; without it there are no `AAAA` records. |
| `zone` | Optional. The Cloudflare zone, when it is larger than the domain (`example.org` for `kurzhaar.example.org`). Empty means the domain is the zone. |

## Checks

CI runs these in the same image, without a token and without applying anything:

```bash
docker run --rm -v "$PWD/deploy/terraform/dns:/work" -w /work hashicorp/terraform:1.17.3 fmt -check -recursive
```

```bash
docker run --rm -v "$PWD/deploy/terraform/dns:/work" -w /work hashicorp/terraform:1.17.3 init -backend=false -input=false
```

```bash
docker run --rm -v "$PWD/deploy/terraform/dns:/work" -w /work hashicorp/terraform:1.17.3 validate
```

```bash
docker run --rm -v "$PWD/deploy/terraform/dns:/work" -w /work hashicorp/terraform:1.17.3 test
```

`terraform test` plans against a mock provider and asserts the exact records: six unproxied `A` records, `AAAA` only with an IPv6 address, one `CAA` record, and a refusal of a bad address. `./deploy/terraform/check.sh` fails if a state file, a variable file or something that looks like a token is committed.

Another DNS provider is a second small module with the same inputs.
