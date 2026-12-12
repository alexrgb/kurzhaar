#!/bin/sh
# Turns the KURZHAAR_* settings into what the Caddyfile needs, refuses a setting that cannot
# work, then runs Caddy. `validate` checks the configuration and exits.
set -eu

domain="${KURZHAAR_DOMAIN:-kurzhaar.localhost}"
tls="${KURZHAAR_TLS:-off}"
http_port="${KURZHAAR_HTTP_PORT:-80}"
https_port="${KURZHAAR_HTTPS_PORT:-443}"

fail() { echo "kurzhaar-web: $1" >&2; exit 2; }

# A host name made of lowercase letters, digits, dots and hyphens only: it is pasted into the
# Caddyfile, so nothing else is allowed.
printf '%s' "$domain" | grep -Eq '^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$' \
  || fail "KURZHAAR_DOMAIN must be a lowercase domain such as kurzhaar.localhost or example.org"
for p in "$http_port" "$https_port"; do
  printf '%s' "$p" | grep -Eq '^[0-9]{1,5}$' || fail "KURZHAAR_HTTP_PORT and KURZHAAR_HTTPS_PORT must be port numbers"
done

global_line=""
case "$tls" in
  off)      scheme="http://"; origin_scheme="http"; port="$http_port"; default_port=80; tls_line="" ;;
  internal) scheme="";        origin_scheme="https"; port="$https_port"; default_port=443; tls_line="tls internal" ;;
  acme)     scheme="";        origin_scheme="https"; port="$https_port"; default_port=443; tls_line=""
    case "$domain" in
      *.localhost|localhost) fail "KURZHAAR_TLS=acme needs a real domain; $domain cannot get a public certificate" ;;
    esac
    [ "$http_port" = 80 ] && [ "$https_port" = 443 ] \
      || fail "KURZHAAR_TLS=acme needs ports 80 and 443; Let's Encrypt cannot reach others" ;;
  *) fail "KURZHAAR_TLS must be off, internal or acme" ;;
esac
# Caddy would redirect http to https without the port people use.
if [ "$tls" != off ] && { [ "$http_port" != 80 ] || [ "$https_port" != 443 ]; }; then
  global_line="auto_https disable_redirects"
fi

suffix=""
[ "$port" = "$default_port" ] || suffix=":$port"

export KURZHAAR_DOMAIN="$domain"
export KURZHAAR_SCHEME="$scheme"
export KURZHAAR_TLS_LINE="$tls_line"
export KURZHAAR_GLOBAL_LINE="$global_line"
export KURZHAAR_ORIGIN_APP="$origin_scheme://app.$domain$suffix"
export KURZHAAR_ORIGIN_ADMIN="$origin_scheme://admin.$domain$suffix"

case "${1:-run}" in
  run)      exec caddy run --config /etc/caddy/Caddyfile --adapter caddyfile ;;
  validate) exec caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile ;;
  *)        exec "$@" ;;
esac
