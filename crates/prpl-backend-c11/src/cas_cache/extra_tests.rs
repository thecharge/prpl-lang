use super::*;

#[test]
fn detect_mem_engine_and_llvm_key_distinguish_inputs() -> io::Result<()> {
    assert_eq!(
        detect_mem_engine("#define PRPL_MEM_ENGINE_SLAB 1\n"),
        "slab"
    );
    assert_eq!(
        detect_mem_engine("#define PRPL_MEM_ENGINE_HEAP 1\n"),
        "heap"
    );
    assert_eq!(
        detect_mem_engine("#define PRPL_FIXED_SLAB 1\n"),
        "fixed_slab"
    );
    assert_eq!(detect_mem_engine("int main(void) { return 0; }"), "tree");
    assert!(!compiler_digest().is_empty());

    let dir = tempfile::tempdir()?;
    let cc = dir.path().join("zig");
    fs::write(&cc, b"zig-v1")?;
    let k1 = llvm_key("define i32 @main()", &["-O3".into()], &cc);
    let k2 = llvm_key("define i32 @main()", &["-O2".into()], &cc);
    let k3 = llvm_key("define i32 @other()", &["-O3".into()], &cc);
    if cache_dir().is_some() {
        assert!(k1.is_some());
        assert_ne!(k1, k2);
        assert_ne!(k1, k3);
    }
    Ok(())
}
