"""Messages raised by the public Python interop API."""

EXECUTION_FAILED = "prpl failed ({}): {}"
MISSING_COLUMN = "missing required column '{}'"
COLUMN_LENGTH = "column '{}' length mismatch"
EXPECTED_TYPE = "row {} {}: expected {}"
INTEGER_RANGE = "row {} {}={} out of bounds [{}, {}]"
TEXT_LENGTH = "row {} {} length {} out of bounds"
