terraform {
  required_version = ">= 1.9"

  required_providers {
    cloudflare = {
      source  = "cloudflare/cloudflare"
      version = "~> 5.0"
    }
  }
  # No backend is declared on purpose: the operator chooses where the state lives, and the state
  # is never committed (ADR-EPS8).
}

# The token is read from the environment variable CLOUDFLARE_API_TOKEN, never from a file.
provider "cloudflare" {}
