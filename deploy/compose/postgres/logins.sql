-- Login roles for the services (ADR-5F8M). The admin migrations create the NOLOGIN group roles
-- that hold the grants; this script, run by the postgres-logins one-shot after them, makes one
-- login per service, a member of its group only. Passwords come from psql variables, so a
-- changed .env takes effect on the next `up`.
SELECT format('CREATE ROLE %I LOGIN', name)
FROM (VALUES ('kurzhaar_admin'), ('kurzhaar_collector_login'), ('kurzhaar_api_login'), ('kurzhaar_dashboard_login')) AS t(name)
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = t.name)
\gexec

ALTER ROLE kurzhaar_admin LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD :'admin_password';
ALTER ROLE kurzhaar_collector_login LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD :'collector_password';
ALTER ROLE kurzhaar_api_login LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD :'api_password';
ALTER ROLE kurzhaar_dashboard_login LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD :'dashboard_password';
GRANT kurzhaar_admin_app TO kurzhaar_admin;
GRANT kurzhaar_collector TO kurzhaar_collector_login;
GRANT kurzhaar_service_reader TO kurzhaar_api_login;
GRANT kurzhaar_dashboard TO kurzhaar_dashboard_login;
