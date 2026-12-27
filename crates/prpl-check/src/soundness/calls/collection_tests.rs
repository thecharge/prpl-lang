use super::{SoundTy as T, SoundnessCtx};

#[test]
fn sort_results_depend_on_the_collection_and_operation() {
    let list = T::List(Box::new(T::Text));
    let index = T::Int(None, None);
    let args = [list.clone(), index.clone()];
    for name in ["radix", "radix_parallel", "unstable", "stable", "topk"] {
        assert_eq!(SoundnessCtx::infer_sort(name, &args), list);
    }
    assert_eq!(SoundnessCtx::infer_sort("nth", &args), T::Text);
    assert_eq!(SoundnessCtx::infer_sort("nth", &[T::Bool]), T::Unknown);
    assert_eq!(SoundnessCtx::infer_sort("stable", &[]), T::Unknown);
    assert_eq!(SoundnessCtx::infer_sort("is_sorted", &args), T::Bool);
    assert_eq!(
        SoundnessCtx::infer_sort("argsort", &args),
        T::List(Box::new(index))
    );
}

#[test]
fn imported_sort_and_search_use_distinct_result_types() {
    let program =
        prpl_syntax::parse("use `std/search`\nuse `std/sort`\n", "collections.prpl").program;
    let mut ctx = SoundnessCtx::new(&program, "collections.prpl");
    let index = T::Int(None, None);
    let list = T::List(Box::new(index.clone()));
    let args = [list.clone(), index.clone()];
    let mut infer = |module, field| ctx.infer_module_call(module, field, &[], &args, 1);
    assert_eq!(infer("sort", "nth"), index);
    for name in ["eytzinger_build", "btree_build"] {
        assert_eq!(infer("search", name), list);
    }
    for name in [
        "binary",
        "lower_bound",
        "upper_bound",
        "interp",
        "eytzinger",
        "btree",
    ] {
        assert_eq!(infer("search", name), index);
    }
    assert_eq!(infer("search", "other"), T::Unknown);
}
