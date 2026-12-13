#!/bin/sh
# No token, state or credential may be stored in the Terraform module or its documentation
# (ADR-EPS8, REQ-RELEASE-3WHM.S2). Run from the repository root.
set -eu
fail=0

# State, plans and variable files are never committed.
bad=$(git ls-files deploy/terraform | grep -E '\.(tfstate|tfplan|tfvars)(\.|$)|\.auto\.tfvars$|crash\.log$' || true)
if [ -n "$bad" ]; then echo "state or variable files are committed:"; echo "$bad"; fail=1; fi

# The provider takes its token from the environment: no token argument anywhere.
if grep -rnE '(api_token|api_key|api_user_service_key|token)[[:space:]]*=' --include='*.tf' --include='*.tfvars' --include='*.hcl' deploy/terraform | grep -v '^deploy/terraform/dns/.terraform'; then
  echo "a provider credential is set in a file"; fail=1
fi

# Nothing in the module or its README looks like a Cloudflare token (40 URL-safe characters).
if grep -rnE '[A-Za-z0-9_-]{40}' --include='*.tf' --include='*.md' --include='*.hcl' --include='*.sh' deploy/terraform | grep -vE '\.terraform\.lock\.hcl|h1:|zh:'; then
  echo "something that looks like a token is in a file"; fail=1
fi

[ "$fail" = 0 ] && echo "terraform files hold no credentials"
exit "$fail"
