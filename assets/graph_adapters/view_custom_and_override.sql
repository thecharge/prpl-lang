CREATE TEMP VIEW IF NOT EXISTS v_custom_fns AS
SELECT name, cyclomatic FROM main.v_functions;

CREATE TEMP VIEW v_functions AS
SELECT 'overridden' AS file, 'custom_fn' AS name, 99 AS cyclomatic;
