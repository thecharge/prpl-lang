//! VM and WASM runtime dispatch for `std/sort` and `std/search`.
#![allow(clippy::cast_precision_loss)]

use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault};
use prpl_stdlib::{search, sort, total_cmp_f64};

fn fault(msg: impl Into<String>, line: usize) -> Control {
    Control::Fault(VmFault::new(prpl_diag::code::F003, line, msg.into()))
}

enum TypedList {
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Texts(Vec<String>),
}

fn classify_list(
    val: &Value,
    allow_text: bool,
    op: &str,
    line: usize,
) -> Result<TypedList, Control> {
    match val {
        Value::FloatList(fs) => Ok(TypedList::Floats(fs.iter().copied().collect())),
        Value::List(xs) => {
            if xs.iter().all(|v| matches!(v, Value::Int(_))) {
                return Ok(TypedList::Ints(
                    xs.iter()
                        .map(|v| match v {
                            Value::Int(i) => *i,
                            _ => 0,
                        })
                        .collect(),
                ));
            }
            if xs
                .iter()
                .all(|v| matches!(v, Value::Float(_) | Value::Int(_)))
            {
                return Ok(TypedList::Floats(
                    xs.iter()
                        .map(|v| match v {
                            Value::Float(f) => *f,
                            Value::Int(i) => *i as f64,
                            _ => 0.0,
                        })
                        .collect(),
                ));
            }
            if allow_text && xs.iter().all(|v| matches!(v, Value::Text(_))) {
                return Ok(TypedList::Texts(
                    xs.iter()
                        .map(|v| match v {
                            Value::Text(s) => s.clone(),
                            _ => String::new(),
                        })
                        .collect(),
                ));
            }
            Err(fault(
                format!("{op} requires a homogeneous numeric/text list"),
                line,
            ))
        }
        _ => Err(fault(format!("{op} expects a list argument"), line)),
    }
}

fn ints_to_val(xs: Vec<i64>) -> Value {
    Value::List(xs.into_iter().map(Value::Int).collect())
}

fn floats_to_val(xs: Vec<f64>) -> Value {
    Value::List(xs.into_iter().map(Value::Float).collect())
}

fn texts_to_val(xs: Vec<String>) -> Value {
    Value::List(xs.into_iter().map(Value::Text).collect())
}

fn expect_int(val: Option<&Value>, op: &str, line: usize) -> Result<i64, Control> {
    match val {
        Some(Value::Int(i)) => Ok(*i),
        _ => Err(fault(format!("{op} expects an int argument"), line)),
    }
}

fn expect_int_list(val: Option<&Value>, op: &str, line: usize) -> Result<Vec<i64>, Control> {
    let Some(v) = val else {
        return Err(fault(format!("{op} expects an int[] argument"), line));
    };
    match classify_list(v, false, op, line)? {
        TypedList::Ints(xs) => Ok(xs),
        _ => Err(fault(format!("{op} requires int[]"), line)),
    }
}

fn sort_ordered(func: &str, list_val: &Value, line: usize) -> Result<Value, Control> {
    let allow_text = matches!(func, "unstable" | "stable" | "argsort" | "is_sorted");
    match classify_list(list_val, allow_text, func, line)? {
        TypedList::Ints(mut xs) => Ok(match func {
            "radix" | "radix_parallel" => ints_to_val(sort::radix_i64(&xs)),
            "unstable" | "stable" => {
                xs.sort_unstable();
                ints_to_val(xs)
            }
            "argsort" => ints_to_val(sort::argsort_i64(&xs)),
            _ => Value::Bool(sort::is_sorted_i64(&xs)),
        }),
        TypedList::Floats(mut xs) => Ok(match func {
            "radix" | "radix_parallel" => floats_to_val(sort::radix_f64(&xs)),
            "unstable" => {
                xs.sort_unstable_by(|a, b| total_cmp_f64(*a, *b));
                floats_to_val(xs)
            }
            "stable" => {
                xs.sort_by(|a, b| total_cmp_f64(*a, *b));
                floats_to_val(xs)
            }
            "argsort" => ints_to_val(sort::argsort_f64(&xs)),
            _ => Value::Bool(sort::is_sorted_f64(&xs)),
        }),
        TypedList::Texts(mut xs) => Ok(match func {
            "unstable" => {
                xs.sort_unstable();
                texts_to_val(xs)
            }
            "stable" => {
                xs.sort();
                texts_to_val(xs)
            }
            "argsort" => ints_to_val(sort::argsort_str(&xs)),
            _ => Value::Bool(sort::is_sorted_str(&xs)),
        }),
    }
}

fn sort_select(
    func: &str,
    list_val: &Value,
    k_val: Option<&Value>,
    line: usize,
) -> Result<Value, Control> {
    let k = expect_int(k_val, func, line)?;
    match classify_list(list_val, false, func, line)? {
        TypedList::Ints(xs) => {
            if func == "nth" {
                sort::nth_i64(&xs, k)
                    .map(Value::Int)
                    .map_err(|m| fault(m, line))
            } else {
                sort::topk_i64(&xs, k)
                    .map(ints_to_val)
                    .map_err(|m| fault(m, line))
            }
        }
        TypedList::Floats(xs) => {
            if func == "nth" {
                sort::nth_f64(&xs, k)
                    .map(Value::Float)
                    .map_err(|m| fault(m, line))
            } else {
                sort::topk_f64(&xs, k)
                    .map(floats_to_val)
                    .map_err(|m| fault(m, line))
            }
        }
        TypedList::Texts(_) => Err(fault(
            format!("sort.{func} requires int[] or float[]"),
            line,
        )),
    }
}

pub(super) fn call_sort(
    _vm: &mut Vm<'_>,
    func: &str,
    args: &[Value],
    line: usize,
) -> Result<Value, Control> {
    let list_val = args
        .first()
        .ok_or_else(|| fault(format!("sort.{func} requires a list argument"), line))?;
    match func {
        "radix" | "radix_parallel" | "unstable" | "stable" | "argsort" | "is_sorted" => {
            sort_ordered(func, list_val, line)
        }
        "nth" | "topk" => sort_select(func, list_val, args.get(1), line),
        _ => Err(fault(format!("unknown std/sort member '{func}'"), line)),
    }
}

fn call_search_heap(func: &str, args: &[Value], line: usize) -> Result<Option<Value>, Control> {
    match func {
        "min_heap_push" => {
            let heap = expect_int_list(args.first(), "search.min_heap_push", line)?;
            let val = expect_int(args.get(1), "search.min_heap_push", line)?;
            Ok(Some(ints_to_val(search::min_heap_push_i64(&heap, val))))
        }
        "min_heap_pop" => {
            let heap = expect_int_list(args.first(), "search.min_heap_pop", line)?;
            let (val, rest) = search::min_heap_pop_i64(&heap);
            let mut rec = indexmap::IndexMap::new();
            rec.insert("value".to_owned(), Value::Int(val));
            rec.insert("heap".to_owned(), ints_to_val(rest));
            Ok(Some(Value::Record(rec)))
        }
        "topk" => {
            let xs = expect_int_list(args.first(), "search.topk", line)?;
            let k = expect_int(args.get(1), "search.topk", line)?;
            Ok(Some(ints_to_val(search::topk_i64(&xs, k))))
        }
        _ => Ok(None),
    }
}

fn call_search_tree(func: &str, args: &[Value], line: usize) -> Result<Option<Value>, Control> {
    match func {
        "eytzinger_build" => {
            let xs = expect_int_list(args.first(), "search.eytzinger_build", line)?;
            Ok(Some(ints_to_val(search::eytzinger_build(&xs))))
        }
        "eytzinger" => {
            let tree = expect_int_list(args.first(), "search.eytzinger", line)?;
            let target = expect_int(args.get(1), "search.eytzinger", line)?;
            Ok(Some(Value::Int(search::eytzinger_search(&tree, target))))
        }
        "btree_build" => {
            let xs = expect_int_list(args.first(), "search.btree_build", line)?;
            Ok(Some(ints_to_val(search::btree_build(&xs))))
        }
        "btree" => {
            let tree = expect_int_list(args.first(), "search.btree", line)?;
            let target = expect_int(args.get(1), "search.btree", line)?;
            Ok(Some(Value::Int(search::btree_search(&tree, target))))
        }
        _ => Ok(None),
    }
}

pub(super) fn call_search(
    _vm: &mut Vm<'_>,
    func: &str,
    args: &[Value],
    line: usize,
) -> Result<Value, Control> {
    if let Some(res) = call_search_heap(func, args, line)? {
        return Ok(res);
    }
    if let Some(res) = call_search_tree(func, args, line)? {
        return Ok(res);
    }
    match func {
        "binary" | "lower_bound" | "upper_bound" | "interp" => {
            let list_val = args
                .first()
                .ok_or_else(|| fault(format!("search.{func} requires a list"), line))?;
            let target = args
                .get(1)
                .ok_or_else(|| fault(format!("search.{func} requires a target"), line))?;
            call_ordered_search(func, list_val, target, line)
        }
        _ => Err(fault(format!("unknown std/search member '{func}'"), line)),
    }
}

fn search_i64_op(func: &str, xs: &[i64], t: i64) -> i64 {
    match func {
        "lower_bound" => search::lower_bound_i64(xs, t),
        "upper_bound" => search::upper_bound_i64(xs, t),
        _ => search::binary_i64(xs, t),
    }
}

fn search_f64_op(func: &str, xs: &[f64], t: f64) -> i64 {
    match func {
        "lower_bound" => search::lower_bound_f64(xs, t),
        "upper_bound" => search::upper_bound_f64(xs, t),
        _ => search::binary_f64(xs, t),
    }
}

fn call_ordered_search(
    func: &str,
    list_val: &Value,
    target: &Value,
    line: usize,
) -> Result<Value, Control> {
    let allow_text = func != "interp";
    match classify_list(list_val, allow_text, func, line)? {
        TypedList::Ints(xs) => Ok(Value::Int(search_i64_op(
            func,
            &xs,
            expect_int(Some(target), func, line)?,
        ))),
        TypedList::Floats(xs) => {
            let t = match target {
                Value::Float(f) => *f,
                Value::Int(i) => *i as f64,
                _ => return Err(fault(format!("search.{func} expects float target"), line)),
            };
            Ok(Value::Int(search_f64_op(func, &xs, t)))
        }
        TypedList::Texts(xs) => {
            let Value::Text(t) = target else {
                return Err(fault(format!("search.{func} expects text target"), line));
            };
            let idx = match func {
                "binary" => search::binary_str(&xs, t),
                "lower_bound" => search::lower_bound_str(&xs, t),
                _ => search::upper_bound_str(&xs, t),
            };
            Ok(Value::Int(idx))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_radix_direct() {
        let row = crate::float_row::FloatRow::plain(vec![3.5, 1.5, 2.5]);
        let input = Value::FloatList(std::sync::Arc::new(row));
        let actual = sort_ordered("radix", &input, 1).ok();
        assert_eq!(
            actual,
            Some(Value::List(vec![
                Value::Float(1.5),
                Value::Float(2.5),
                Value::Float(3.5)
            ]))
        );
    }
}
