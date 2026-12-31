-- Sentry SDKs need a numeric project id and a key that is safe to publish. The
-- report key can only send errors, so it is stored as it is, to be shown again.
ALTER TABLE projects
  ADD COLUMN number BIGINT GENERATED ALWAYS AS IDENTITY UNIQUE,
  ADD COLUMN report_key TEXT NOT NULL UNIQUE
    DEFAULT replace(gen_random_uuid()::text, '-', '');

-- History still can't be edited, but old entries may now be cleaned up.
DROP TRIGGER ledger_immutable_trigger ON ledger;
CREATE TRIGGER ledger_immutable_trigger
  BEFORE UPDATE ON ledger
  FOR EACH ROW EXECUTE FUNCTION raise_immutable_error();
CREATE INDEX idx_ledger_created ON ledger(created_at);

ALTER TABLE errors ALTER COLUMN status SET NOT NULL;
CREATE INDEX idx_errors_project_status_seen ON errors(project_id, status, last_seen_at DESC);
DROP INDEX idx_errors_project_status;
