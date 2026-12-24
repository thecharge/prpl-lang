//! Method results used by both the structural and the refinement checkers.
pub(crate) enum MethodResult {
    Int,
    Float,
    Bool,
    Text,
    Texts,
    Sequence,
    Receiver,
    Element,
    List,
    Unknown,
}

pub(crate) fn method_result(method: &str) -> MethodResult {
    match method {
        "index_of" | "to_int" | "byte_at" | "byte_len" => MethodResult::Int,
        "to_float" | "sqrt" => MethodResult::Float,
        "contains" | "starts_with" | "ends_with" | "some" | "every" | "has" => MethodResult::Bool,
        "upper" | "lower" | "trim" | "replace" | "join" | "repeat" | "to_text" | "fmt" => {
            MethodResult::Text
        }
        "split" | "chars" | "lines" | "chunks" => MethodResult::Texts,
        "slice" | "take" | "drop" | "reverse" | "sort" | "unique" | "filter" | "push"
        | "concat" => MethodResult::Sequence,
        "min" | "max" | "clamp" => MethodResult::Receiver,
        "get" | "find" => MethodResult::Element,
        "map" | "chunk" | "flatten" | "enumerate" | "zip" | "entries" => MethodResult::List,
        _ => MethodResult::Unknown,
    }
}
