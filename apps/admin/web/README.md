# admin-web

The admin app (ADR-FW1N): a Next.js app built as static files and served on `admin.<domain>` by the web edge. It uses the admin backend on `admin-api.<domain>` and shares the sign-in, the session handling and the base styles with the dashboard through `packages/web-shared`.

- **Sites** (REQ-WEB-GM5B.S1): add, rename, change the time zone, disable and delete a site; add and revoke its keys. A delete asks again first.
- **API keys** (S2): a name, scopes, optional sites and expiry. The key is shown once, with a copy button; afterwards only its first characters are known. Keys can be revoked.
- **Users** (S4, owners only): add a user, change a role, disable or enable. The backend refuses to remove the last owner and the app shows its message.
- **Roles** (S3): `sectionsFor(role)` decides what is offered; the backend checks the role again on every call.
- The address of the backend is the address of the page with `admin.` replaced by `admin-api.`, so the build has no settings.

```
pnpm --filter @kurzhaar/admin-web test
pnpm --filter @kurzhaar/admin-web build   # writes out/
```
