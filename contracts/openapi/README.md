# OpenAPI documents

Generated OpenAPI documents of public-api, admin-api and dashboard-api.

- `admin-api.json`: generated from `apps/admin/api` by `pnpm --filter @kurzhaar/admin-api openapi`; a test there fails when this file is stale. Do not edit it by hand.
- `public-api.json`: generated from `services/public-api` by `cargo run -p kurzhaar-public-api -- openapi > contracts/openapi/public-api.json`; a test there fails when this file is stale. Do not edit it by hand.
