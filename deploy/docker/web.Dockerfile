# The web edge (ADR-FW1N, ADR-EPS8): Caddy, the only container that listens for people, the
# collector's callers and API clients. The build context is the repository root.
#   docker build -f deploy/docker/web.Dockerfile .
FROM node:24-alpine AS build
RUN corepack enable
WORKDIR /src
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY packages/web-shared ./packages/web-shared
COPY apps/dashboard/web ./apps/dashboard/web
COPY apps/admin/web ./apps/admin/web
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile --filter "@kurzhaar/dashboard-web..." --filter "@kurzhaar/admin-web..." \
 && pnpm --filter @kurzhaar/dashboard-web run build \
 && pnpm --filter @kurzhaar/admin-web run build

FROM caddy:2.10-alpine
COPY deploy/web/Caddyfile /etc/caddy/Caddyfile
COPY deploy/web/entrypoint.sh /usr/local/bin/kurzhaar-web
# The two web apps are static files.
COPY --from=build /src/apps/dashboard/web/out /srv/app
COPY --from=build /src/apps/admin/web/out /srv/admin
RUN chmod 0555 /usr/local/bin/kurzhaar-web
EXPOSE 80 443
# An internal listener, not published: only for the health check.
HEALTHCHECK --interval=5s --timeout=3s --retries=12 --start-period=5s CMD ["wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8088/healthz"]
ENTRYPOINT ["/usr/local/bin/kurzhaar-web"]
CMD ["run"]
