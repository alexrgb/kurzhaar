variable "domain" {
  description = "The domain of the installation, the same as KURZHAAR_DOMAIN, for example kurzhaar.example.org."
  type        = string

  validation {
    condition     = can(regex("^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\\.)+[a-z]{2,63}$", var.domain))
    error_message = "domain must be a lowercase domain name such as kurzhaar.example.org."
  }
}

variable "zone" {
  description = "The Cloudflare zone that holds the records, when it is not the domain itself (for example example.org for kurzhaar.example.org). Empty means the domain is the zone."
  type        = string
  default     = ""
}

variable "server_ipv4" {
  description = "The public IPv4 address of the machine that runs the compose stack."
  type        = string

  validation {
    condition     = can(cidrhost("${var.server_ipv4}/32", 0))
    error_message = "server_ipv4 must be an IPv4 address."
  }
}

variable "server_ipv6" {
  description = "The public IPv6 address of the machine, if it has one. Empty means no AAAA records."
  type        = string
  default     = ""

  validation {
    condition     = var.server_ipv6 == "" || can(cidrhost("${var.server_ipv6}/128", 0))
    error_message = "server_ipv6 must be an IPv6 address or empty."
  }
}
