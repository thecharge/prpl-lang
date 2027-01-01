CREATE TEMP VIEW IF NOT EXISTS v_go_summary AS
SELECT file, name, cyclomatic FROM v_functions WHERE file LIKE '%.go';
