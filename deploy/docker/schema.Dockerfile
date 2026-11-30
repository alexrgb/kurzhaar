# Applies the ClickHouse schema (ADR-M898). One-shot: it exits when the migrations are applied.
#   docker build -f deploy/docker/schema.Dockerfile .
# The build context is the repository root.
FROM node:24-alpine
WORKDIR /app/schema
COPY schema/targets.json ./
COPY schema/templates ./templates
COPY schema/migrate/package.json ./migrate/package.json
COPY schema/migrate/src ./migrate/src
USER node
ENTRYPOINT ["node", "/app/schema/migrate/src/cli.ts"]
