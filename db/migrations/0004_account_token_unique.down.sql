BEGIN;

DROP INDEX IF EXISTS uq_accounting_effects_account_token;

DELETE FROM schema_migrations WHERE version = 4;

COMMIT;
