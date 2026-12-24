use super::{BpeModel, bpe_piece, build_byte_tables, model};

fn project() -> BpeModel {
    model::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/bpe_tokenizer/tokenizer.json"
    ))
    .expect("project tokenizer")
}

fn exhaustive(model: &BpeModel, table: &[String; 256], piece: &[u8]) -> Vec<i64> {
    let mut ids: Vec<_> = piece
        .iter()
        .map(|&b| model.vocab[&table[usize::from(b)]])
        .collect();
    while let Some((_, index, merged)) = ids
        .windows(2)
        .enumerate()
        .filter_map(|(i, x)| {
            model
                .merges
                .get(&(x[0], x[1]))
                .map(|&(rank, id)| (rank, i, id))
        })
        .min()
    {
        ids[index] = merged;
        ids.remove(index + 1);
    }
    ids
}

#[test]
fn ranked_pairs_match_full_rescan() {
    let mut model = project();
    let (b2u, _) = build_byte_tables();
    for piece in [
        "a".repeat(513),
        "abababa".repeat(80),
        "abc".repeat(342),
        "messages".repeat(90),
        "Hello".repeat(210),
        "tooool".repeat(41),
    ] {
        let expected = exhaustive(&model, &b2u, piece.as_bytes());
        assert_eq!(bpe_piece(&mut model, &b2u, piece.as_bytes()), expected);
    }
}

#[test]
fn eviction_preserves_ids_and_limits_payload() {
    let mut model = project();
    let (b2u, _) = build_byte_tables();
    let first = bpe_piece(&mut model, &b2u, b"Hello");
    for i in 0..9000 {
        let piece = format!("{i:0128}");
        bpe_piece(&mut model, &b2u, piece.as_bytes());
        assert!(model.cached_bytes <= 1024 * 1024);
    }
    assert!(!model.cache.contains_key(b"Hello".as_slice()));
    assert_eq!(bpe_piece(&mut model, &b2u, b"Hello"), first);
    assert_eq!(
        model.cached_bytes,
        model
            .cache
            .iter()
            .map(|(key, value)| key.len() + std::mem::size_of_val(value.as_slice()))
            .sum::<usize>()
    );
    let before = model.cached_bytes;
    bpe_piece(&mut model, &b2u, &[b'x'; 257]);
    assert_eq!(model.cached_bytes, before);
}
