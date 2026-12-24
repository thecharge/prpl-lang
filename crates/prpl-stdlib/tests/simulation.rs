//! Check assignment of stream positions independently of worker order.
use prpl_stdlib::array::Stream;
use sha2::{Digest, Sha256};

#[test]
fn signed_seeds_keep_all_bits() {
    assert_eq!(Stream::new(0).word(0), 0xe220_a839);
    assert_eq!(Stream::new(-1).word(1), 3_919_575_143);
    assert_ne!(Stream::new(0).word(0), Stream::new(i64::MIN).word(0));
    // The pre-mix state zero must remain zero and reach the closed endpoint.
    assert_eq!(
        Stream::new(7_046_029_254_386_353_131).uniform(0).to_bits(),
        0
    );
    assert!(Stream::window(i64::MAX, 1).is_err());
    assert!(Stream::window(-1, 1).is_err());
    assert!(Stream::window(1, -1).is_err());
    assert!(Stream::window(i64::MAX, 0).unwrap().is_empty());
}

#[test]
fn freeze_first_sixty_four_words() {
    let mut digest = Sha256::new();
    for index in 0..64 {
        digest.update(Stream::new(17).word(index).to_le_bytes());
    }
    assert_eq!(
        format!("{:x}", digest.finalize()),
        "456a8cd3cb99b89ddf25ef12f7a7a27270ab008b4ca34ea3b992245f02569e22"
    );
}

fn sample(index: u64) -> (u32, u64, u64) {
    let rng = Stream::new(17);
    (
        rng.word(index),
        rng.uniform(index).to_bits(),
        rng.normal(index).to_bits(),
    )
}

#[test]
fn interleaving_and_collecting_workers_in_reverse_preserves_the_whole_stream() {
    let reference: Vec<_> = (0..1025).map(sample).collect();
    for workers in [1, 2, 3, 7, 16] {
        let handles: Vec<_> = (0..workers)
            .map(|id| {
                std::thread::spawn(move || {
                    (id..1025_u64)
                        .step_by(usize::try_from(workers).unwrap())
                        .map(|i| (i, sample(i)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut got = vec![None; reference.len()];
        for handle in handles.into_iter().rev() {
            for (i, value) in handle.join().unwrap() {
                assert!(got[usize::try_from(i).unwrap()].replace(value).is_none());
            }
        }
        assert!(
            got.into_iter()
                .map(Option::unwrap)
                .eq(reference.iter().copied())
        );
    }
}
