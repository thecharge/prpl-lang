//! Public contracts for hosted labeled columns.
macro_rules! members {
    ($(($name:ident, $arity:literal, $signature:literal, $help:literal)),* $(,)?) => {
        /// Entry points for the native emitter.
        pub const NAMES: &[&str] = &[$(stringify!($name)),*];
        pub(crate) const MEMBERS: &[crate::catalog::StdMemberSpec] = &[
            $(crate::catalog::std_m(stringify!($name), concat!("frame.", stringify!($name), $signature), $help)),*
        ];
        /// Exact operand count checked before execution.
        pub fn arity(method: &str) -> Option<usize> {
            match method {
                $(stringify!($name) => Some($arity),)*
                _ => None,
            }
        }
    };
}

members! {
    (group_fixed,3,"(block: text, separator: text, places: int): record","Group unquoted key and fixed-point rows in first-seen order. Get groups of key, low, high, total and count in scaled integers. A bad row returns empty groups and its one-based error_row."),
    (read_parquet,2,"(bytes: int[], names: text[]): record","Read flat uncompressed Parquet with plain v1 pages. List columns in output order or use [] for all columns."),
    (to_parquet,1,"(table: record): int[]","Encode nullable columns as uncompressed Parquet bytes. Use reset_index to include row labels."),
    (rolling,6,"(table: record, name: text, width: int, min_periods: int, op: text, previous: record): record","Return result and carry frames for a trailing window. Start with head(table, 0). Pass carry to the next chunk."),
    (describe,2,"(table: record, names: text[]): record","Summarize present finite numbers with count, mean, sample deviation, minimum, quartiles and maximum."),
    (resample,6,"(table: record, time: text, name: text, unit: text, zone: text, op: text): record","Group UTC milliseconds by hour, day or month. Hour labels include the UTC offset. Give a zone name and sum, count, mean, min or max."),
    (pivot_table,5,"(table: record, index: text, columns: text, values: text, op: text): record","Turn distinct text keys into columns. Reduce repeated cells by sum, mean, min, max or count. Skip missing keys."),
    (melt,3,"(table: record, ids: text[], values: text[]): record","Stack columns with the same type in request order. Keep the identifier columns and add variable and value."),
    (apply,5,"(table: record, name: text, input_type: text, output_type: text, f: fn): record","Apply a pure scalar function to each present value in one column. Give literal input and output types."),
    (astype,3,"(table: record, name: text, dtype: text): record","Convert one column. A failed conversion identifies the column and the first bad row, counting from one."),
    (read_csv,3,"(chunks: text[], dtypes: text[], null_marker: text): record","Read CSV text chunks with a header. Give one dtype per column. Quoted newlines stay inside the field."),
    (to_csv,2,"(table: record, null_marker: text): text","Write CSV text with a header. Use reset_index to keep row labels. Pick a marker distinct from every present value."),
    (join, 3, "(left: record, right: record, how: text): record", "Match duplicate row labels using inner, left, right or outer join."),
    (merge, 4, "(left: record, right: record, names: text[], how: text): record", "Match rows on one or more columns. Rename overlapping non-key columns first."),
    (groupby, 3, "(table: record, names: text[], include_null: bool): record", "Keep first group order. Return key rows, group sizes and the grouped table."),
    (agg, 3, "(groups: record, name: text, operations: text[]): record", "Return the key columns and requested group reductions in order."),
    (sum, 2, "(groups: record, name: text): record", "Sum present entries per group with checked i64 or binary64 tree addition."),
    (mean, 2, "(groups: record, name: text): record", "Average present values as binary64. Empty groups have no mean."),
    (min, 2, "(groups: record, name: text): record", "Keep the smallest present numeric entry in each group or mark it missing."),
    (max, 2, "(groups: record, name: text): record", "Keep the largest present numeric entry in each group or mark it missing."),
    (count, 2, "(groups: record, name: text): record", "Count present entries in each group, including valid NaNs and empty text."),
    (positions, 2, "(labels: T[], key: T): int[]", "Find all positions of an index label, even across separated runs."),
    (unique, 2, "(table: record, name: text): record", "Keep each first occurrence with its original index, including one missing value."),
    (value_counts, 3, "(table: record, name: text, include_null: bool): record", "Count each value and order by decreasing count, then first appearance."),
    (sort_values, 3, "(table: record, name: text, ascending: bool): record", "Sort rows stably by one column, leaving missing values last."),
    (drop_duplicates, 3, "(table: record, names: text[], keep: text): record", "Keep first, last or none for repeated keys. Preserve input order."),
    (concat, 2, "(left: record, right: record): record", "Append rows and align columns by name. Mark absent columns missing."),
    (Index, 1, "(labels: T[]): T[]", "Keep ordered integer or text row labels, including repeats."),
    (Categorical, 2, "(values: text[], categories: text[]): record", "Encode labels as zero-based positions in the given unique category order."),
    (column, 4, "(name: text, dtype: text, data: T[], valid: bool[]): record", "Pack validity bits separately from i32, i64, f64, text or bool data. A true bit means present."),
    (new, 3, "(index: T[], names: text[], columns: record[]): record", "Align columns to the requested names and check every length against the index."),
    (values, 2, "(table: record, name: text): T[]", "Read the raw column, including placeholders. Check isna for missing rows."),
    (isna, 2, "(table: record, name: text): bool[]", "Return true for absent cells. Valid NaNs and empty strings stay present."),
    (head, 2, "(table: record, n: int): record", "Take the first n rows. A negative count excludes the last rows."),
    (tail, 2, "(table: record, n: int): record", "Take the last n rows. A negative count excludes the first rows."),
    (iloc, 3, "(table: record, start: int, stop: int): record", "Slice by position, excluding stop. Negative positions count from the end."),
    (loc, 3, "(table: record, start: T, stop: T): record", "Include both labels and contiguous repeats. Reject missing or ambiguous endpoints."),
    (filter, 2, "(table: record, mask: bool[]): record", "Keep true rows in order. Resolve missing mask entries before filtering."),
    (select, 2, "(table: record, names: text[]): record", "Project distinct columns in the requested order."),
    (drop, 2, "(table: record, name: text): record", "Remove a named column. Missing names are errors."),
    (rename, 3, "(table: record, old: text, name: text): record", "Change a column name while preserving position. Reject conflicting names."),
    (assign, 2, "(table: record, column: record): record", "Replace a column by name or append it. Match the row count."),
    (reset_index, 2, "(table: record, name: text): record", "Move labels into a new first column and renumber from zero."),
    (copy, 1, "(table: record): record", "Copy row labels, values and validity bits into a separate frame."),
    (dropna, 2, "(table: record, names: text[]): record", "Keep rows present in every selected column."),
    (fillna, 3, "(table: record, name: text, value: T): record", "Fill absent entries with a value of the column type."),
    (replace, 4, "(table: record, name: text, from: T, to: T): record", "Replace exact matches in present cells only."),
}
