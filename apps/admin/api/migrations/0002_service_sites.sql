-- spec: REQ-API-M0SM
-- The sites the public API may name (ADR-12D0): every site that is not deleted.
-- A disabled site stays listed, because its collected numbers can still be read.

CREATE VIEW service_sites AS
  SELECT id, name, timezone
  FROM sites
  WHERE deleted_at IS NULL;

GRANT SELECT ON service_sites TO kurzhaar_admin_app, kurzhaar_service_reader;
