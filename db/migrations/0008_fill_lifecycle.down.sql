BEGIN;

DROP TABLE IF EXISTS fill_lifecycle;

DELETE FROM schema_migrations WHERE version = 8;

COMMIT;
