//! Built-in offline English, systems programming, and PRPL dictionary.

pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    include_str!("../data/words.txt")
        .lines()
        .chain(include_str!("../data/prpl-terms.txt").lines())
}

pub(crate) fn corrections() -> impl Iterator<Item = (&'static str, &'static str)> {
    include_str!("../data/corrections.tsv").lines().map(|line| {
        line.split_once('\t')
            .expect("each dictionary correction has a tab between its words")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SpellChecker, SpellConfig};

    #[test]
    fn builtin_lessons_keep_spelling_checks_for_technical_terms() {
        let checker = SpellChecker::new(SpellConfig::default());
        for (term, typo) in [
            ("Greek", "Greeek"),
            ("infinity", "infinnty"),
            ("Hopf", "Hopff"),
            ("loom", "looom"),
            ("tour", "touur"),
            ("pow", "poww"),
            ("descriptor", "descriptr"),
            ("processor", "procesor"),
            ("shader", "shadr"),
            ("transmit", "transmt"),
            ("readback", "readbck"),
            ("ROCm", "roccm"),
            ("UART", "uaart"),
            ("affinity", "affinitty"),
            ("operand", "operrand"),
        ] {
            assert!(checker.check_word(typo).is_some());
            assert_eq!(checker.check_word(term), None);
        }
    }

    #[test]
    fn loads_every_word_and_correction_into_the_offline_checker() {
        let checker = SpellChecker::new(SpellConfig::default());
        for word in words() {
            assert!(!word.trim().is_empty());
            assert!(checker.words.contains(word), "{word}");
            assert_eq!(checker.check_word(word), None);
        }
        for (misspelling, replacement) in corrections() {
            assert!(!misspelling.is_empty() && !replacement.trim().is_empty());
            if !checker.words.contains(misspelling) {
                assert_eq!(checker.known_typos[misspelling], replacement);
            }
        }
    }
}
