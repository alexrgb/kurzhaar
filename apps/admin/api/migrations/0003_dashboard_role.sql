-- spec: REQ-DASHBOARD-XPJ4
-- The dashboard backend (ADR-FW1N) reads the site list and nothing else: its login is a member
-- of this role, which can select from the view `service_sites` only. It cannot read API key
-- hashes, users, sessions or the audit log.

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'kurzhaar_dashboard') THEN
    CREATE ROLE kurzhaar_dashboard NOLOGIN;
  END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO kurzhaar_dashboard;
GRANT SELECT ON service_sites TO kurzhaar_dashboard;
