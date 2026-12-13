# The dashboard backend (ADR-FW1N): read-only statistics for the signed-in users of the dashboard.
#   docker build -f deploy/docker/dashboard-api.Dockerfile .
# The build context is the repository root; the query templates are shared with the public API.
FROM node:24-alpine AS build
RUN corepack enable
WORKDIR /src
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/dashboard/api ./apps/dashboard/api
COPY schema/templates/queries ./schema/templates/queries
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile --filter @kurzhaar/dashboard-api \
 && pnpm --filter @kurzhaar/dashboard-api run build \
 && pnpm --filter @kurzhaar/dashboard-api deploy --prod --legacy /out \
 && rm -rf /out/dist/test /out/test /out/src

FROM node:24-alpine
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build /out ./
USER node
EXPOSE 8091
# `healthcheck` asks the running service on this host for /readyz.
HEALTHCHECK --interval=10s --timeout=5s --retries=6 --start-period=15s CMD ["node", "dist/src/cli.js", "healthcheck"]
ENTRYPOINT ["node", "dist/src/cli.js"]
CMD ["serve"]
