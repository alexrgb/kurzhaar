# The web edge (ADR-FW1N, ADR-EPS8): Caddy, the only container that listens for people, the
# collector's callers and API clients. The build context is the repository root.
#   docker build -f deploy/docker/web.Dockerfile .
FROM caddy:2.10-alpine
COPY deploy/web/Caddyfile /etc/caddy/Caddyfile
COPY deploy/web/entrypoint.sh /usr/local/bin/kurzhaar-web
# The two web apps are copied here when they exist; until then each shows a plain notice.
COPY deploy/web/placeholder/app /srv/app
COPY deploy/web/placeholder/admin /srv/admin
RUN chmod 0555 /usr/local/bin/kurzhaar-web
EXPOSE 80 443
# An internal listener, not published: only for the health check.
HEALTHCHECK --interval=5s --timeout=3s --retries=12 --start-period=5s CMD ["wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8088/healthz"]
ENTRYPOINT ["/usr/local/bin/kurzhaar-web"]
CMD ["run"]
