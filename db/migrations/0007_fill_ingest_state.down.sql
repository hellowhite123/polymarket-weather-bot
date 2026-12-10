BEGIN;

DROP TABLE IF EXISTS fill_ingest_state;

DELETE FROM schema_migrations WHERE version = 7;

COMMIT;
