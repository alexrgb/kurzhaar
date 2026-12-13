# A plan against a mock provider: no account, no token, no network call to Cloudflare.
mock_provider "cloudflare" {
  mock_data "cloudflare_zone" {
    defaults = {
      zone_id = "zone-1"
    }
  }
}

variables {
  domain      = "kurzhaar.example.org"
  server_ipv4 = "203.0.113.10"
}

# verifies: REQ-RELEASE-3WHM.S1 (A records for the six hosts, unproxied, and one CAA record)
run "ipv4_only" {
  command = plan

  assert {
    condition     = toset(keys(cloudflare_dns_record.a)) == toset(["admin", "admin-api", "api", "app", "app-api", "collect"])
    error_message = "there must be one A record for each of the six hosts"
  }
  assert {
    condition     = alltrue([for r in cloudflare_dns_record.a : r.content == "203.0.113.10" && r.proxied == false && r.type == "A"])
    error_message = "every A record points to the server and is not proxied"
  }
  assert {
    condition     = cloudflare_dns_record.a["app-api"].name == "app-api.kurzhaar.example.org"
    error_message = "a record is named host.domain"
  }
  assert {
    condition     = length(cloudflare_dns_record.aaaa) == 0
    error_message = "no AAAA record without an IPv6 address"
  }
  assert {
    condition     = cloudflare_dns_record.caa.data.tag == "issue" && cloudflare_dns_record.caa.data.value == "letsencrypt.org" && cloudflare_dns_record.caa.name == "kurzhaar.example.org"
    error_message = "one CAA record lets only Let's Encrypt issue"
  }
}

run "with_ipv6" {
  command = plan

  variables {
    server_ipv6 = "2001:db8::10"
  }

  assert {
    condition     = length(cloudflare_dns_record.aaaa) == 6 && alltrue([for r in cloudflare_dns_record.aaaa : r.content == "2001:db8::10" && r.proxied == false])
    error_message = "six unproxied AAAA records with the IPv6 address"
  }
}

run "domain_inside_a_larger_zone" {
  command = plan

  variables {
    zone = "example.org"
  }

  assert {
    condition     = length(cloudflare_dns_record.a) == 6 && cloudflare_dns_record.a["app"].name == "app.kurzhaar.example.org"
    error_message = "a subdomain of a zone keeps its own names"
  }
}

run "bad_input_is_refused" {
  command = plan

  variables {
    server_ipv4 = "not-an-address"
  }

  expect_failures = [var.server_ipv4]
}
