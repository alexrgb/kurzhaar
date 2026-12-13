# The DNS records of one Kurzhaar installation (ADR-EPS8, REQ-RELEASE-3WHM): an A record, and an
# AAAA record when an IPv6 address is given, for each of the six hosts, plus one CAA record that
# lets only Let's Encrypt issue certificates. The records are not proxied: a proxy would see every
# visitor and every tracked request, and would stand between Caddy and the HTTP-01 challenge.

locals {
  hosts = ["app", "app-api", "admin", "admin-api", "collect", "api"]
  zone  = var.zone == "" ? var.domain : var.zone
}

data "cloudflare_zone" "this" {
  filter = {
    name = local.zone
  }
}

locals {
  zone_id = data.cloudflare_zone.this.zone_id
}

resource "cloudflare_dns_record" "a" {
  for_each = toset(local.hosts)

  zone_id = local.zone_id
  name    = "${each.key}.${var.domain}"
  type    = "A"
  content = var.server_ipv4
  ttl     = 300
  proxied = false
  comment = "Kurzhaar ${each.key}"
}

resource "cloudflare_dns_record" "aaaa" {
  for_each = var.server_ipv6 == "" ? toset([]) : toset(local.hosts)

  zone_id = local.zone_id
  name    = "${each.key}.${var.domain}"
  type    = "AAAA"
  content = var.server_ipv6
  ttl     = 300
  proxied = false
  comment = "Kurzhaar ${each.key}"
}

resource "cloudflare_dns_record" "caa" {
  zone_id = local.zone_id
  name    = var.domain
  type    = "CAA"
  ttl     = 300
  comment = "Kurzhaar: only Let's Encrypt may issue certificates"

  data = {
    flags = 0
    tag   = "issue"
    value = "letsencrypt.org"
  }
}
