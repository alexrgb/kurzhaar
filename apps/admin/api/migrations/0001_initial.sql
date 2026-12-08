-- spec: REQ-ADMIN-7GC4, REQ-ADMIN-M6W0, REQ-ADMIN-8YFB
-- The first schema of the admin backend (ADR-5F8M, docs/data-model.md).
-- Applied by `kurzhaar-admin migrate` in one transaction; never edit it once released.

-- Group roles. Roles belong to the whole server, so another database on it may
-- have created them already, perhaps at this very moment. A role made in advance by
-- a database administrator lets this run without the right to create roles.
DO $$
DECLARE r text;
BEGIN
  FOREACH r IN ARRAY ARRAY['kurzhaar_admin_app', 'kurzhaar_collector', 'kurzhaar_service_reader'] LOOP
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = r) THEN
      BEGIN
        EXECUTE format('CREATE ROLE %I NOLOGIN', r);
      EXCEPTION WHEN duplicate_object OR unique_violation THEN
        NULL;
      END;
    END IF;
  END LOOP;
END $$;

REVOKE CREATE ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO kurzhaar_admin_app, kurzhaar_collector, kurzhaar_service_reader;

-- Sites and their public keys -------------------------------------------------

CREATE TABLE sites (
  id          text PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9_-]{0,63}$'),
  name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
  timezone    text NOT NULL DEFAULT 'UTC',
  enabled     boolean NOT NULL DEFAULT true,
  created_at  timestamptz NOT NULL DEFAULT now(),
  deleted_at  timestamptz
);

CREATE TABLE site_keys (
  key         text PRIMARY KEY CHECK (key ~ '^[A-Za-z0-9_-]{1,128}$'),
  site_id     text NOT NULL REFERENCES sites (id),
  created_at  timestamptz NOT NULL DEFAULT now(),
  revoked_at  timestamptz
);
CREATE INDEX site_keys_site_id ON site_keys (site_id);

-- Daily session salts: unlogged, so never in the write-ahead log (ADR-DW71).
CREATE UNLOGGED TABLE session_salts (
  day   date PRIMARY KEY,
  salt  bytea NOT NULL CHECK (octet_length(salt) = 32)
);

-- Users and sessions ----------------------------------------------------------

CREATE TABLE users (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  email          text NOT NULL CHECK (email ~ '^[^@\s]+@[^@\s]+$'),
  password_hash  text NOT NULL,
  role           text NOT NULL CHECK (role IN ('viewer', 'admin', 'owner')),
  created_at     timestamptz NOT NULL DEFAULT now(),
  disabled_at    timestamptz
);
CREATE UNIQUE INDEX users_email ON users (lower(email));

CREATE TABLE refresh_sessions (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id     uuid NOT NULL REFERENCES users (id),
  token_hash  text NOT NULL UNIQUE CHECK (token_hash ~ '^[0-9a-f]{64}$'),
  created_at  timestamptz NOT NULL DEFAULT now(),
  expires_at  timestamptz NOT NULL,
  revoked_at  timestamptz
);
CREATE INDEX refresh_sessions_user_id ON refresh_sessions (user_id);

-- API keys (ADR-0GM5) ---------------------------------------------------------

CREATE TABLE api_keys (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  prefix      text NOT NULL UNIQUE CHECK (prefix ~ '^kz_live_[0-9A-Za-z]{4}$'),
  hash        text NOT NULL UNIQUE CHECK (hash ~ '^[0-9a-f]{64}$'),
  name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
  scopes      text[] NOT NULL CHECK (
                cardinality(scopes) > 0
                AND scopes <@ ARRAY['read:stats', 'read:events', 'stream:read']),
  site_ids    text[] NOT NULL DEFAULT '{}',
  created_by  uuid REFERENCES users (id),
  created_at  timestamptz NOT NULL DEFAULT now(),
  expires_at  timestamptz,
  revoked_at  timestamptz
);

-- Audit log: append-only for the service role --------------------------------

CREATE TABLE audit_log (
  id       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  at       timestamptz NOT NULL DEFAULT now(),
  actor    text NOT NULL,
  action   text NOT NULL,
  target   text NOT NULL DEFAULT '',
  details  jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX audit_log_at ON audit_log (at);

-- Views: the contract with the Rust services ----------------------------------

CREATE VIEW collector_site_keys AS
  SELECT k.key, k.site_id
  FROM site_keys k
  JOIN sites s ON s.id = k.site_id
  WHERE s.enabled AND s.deleted_at IS NULL AND k.revoked_at IS NULL;

CREATE VIEW collector_salts AS
  SELECT day, salt
  FROM session_salts
  WHERE day BETWEEN (now() AT TIME ZONE 'UTC')::date AND (now() AT TIME ZONE 'UTC')::date + 1;

CREATE VIEW service_api_keys AS
  SELECT prefix, hash, scopes, site_ids, expires_at, revoked_at
  FROM api_keys;

-- Notifications on commit (REQ-ADMIN-M6W0). Triggers fire for any writer, so a
-- change made by hand in psql reaches the collector too. Postgres folds equal
-- notifications of one transaction into one and drops them on rollback.

CREATE FUNCTION notify_kurzhaar_sites() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM pg_notify('kurzhaar_sites', '');
  RETURN NULL;
END $$;

CREATE FUNCTION notify_kurzhaar_api_keys() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM pg_notify('kurzhaar_api_keys', '');
  RETURN NULL;
END $$;

CREATE TRIGGER sites_notify AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON sites
  FOR EACH STATEMENT EXECUTE FUNCTION notify_kurzhaar_sites();
CREATE TRIGGER site_keys_notify AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON site_keys
  FOR EACH STATEMENT EXECUTE FUNCTION notify_kurzhaar_sites();
CREATE TRIGGER api_keys_notify AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON api_keys
  FOR EACH STATEMENT EXECUTE FUNCTION notify_kurzhaar_api_keys();

-- Privileges --------------------------------------------------------------------
-- Rows are never deleted from sites, site_keys, api_keys, users or audit_log by
-- the service: sites are deleted by a time, keys are revoked, users disabled.

GRANT SELECT, INSERT, UPDATE ON sites, site_keys, api_keys, users TO kurzhaar_admin_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON session_salts, refresh_sessions TO kurzhaar_admin_app;
GRANT MAINTAIN ON session_salts TO kurzhaar_admin_app;
GRANT SELECT, INSERT ON audit_log TO kurzhaar_admin_app;
GRANT SELECT ON collector_site_keys, collector_salts, service_api_keys TO kurzhaar_admin_app;

GRANT SELECT ON collector_site_keys, collector_salts TO kurzhaar_collector;
GRANT SELECT ON service_api_keys TO kurzhaar_service_reader;
