# The admin backend (ADR-5F8M): `migrate`, `serve` and `create-owner` in one image.
#   docker build -f deploy/docker/admin.Dockerfile .
# The build context is the repository root.
FROM node:24-alpine AS build
RUN corepack enable
WORKDIR /src
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/admin/api ./apps/admin/api
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile --filter @kurzhaar/admin-api \
 && pnpm --filter @kurzhaar/admin-api run build \
 && pnpm --filter @kurzhaar/admin-api deploy --prod --legacy /out \
 && rm -rf /out/dist/test /out/test /out/src

FROM node:24-alpine
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build /out ./
USER node
EXPOSE 8090 9091
# `healthcheck` asks the running service on this host for /readyz.
HEALTHCHECK --interval=10s --timeout=5s --retries=6 --start-period=15s CMD ["node", "dist/src/cli.js", "healthcheck"]
ENTRYPOINT ["node", "dist/src/cli.js"]
CMD ["serve"]
