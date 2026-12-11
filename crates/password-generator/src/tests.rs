use super::*;

const ALL: &[CharacterGroup] = &[
    CharacterGroup::Lowercase,
    CharacterGroup::Uppercase,
    CharacterGroup::Digits,
    CharacterGroup::Symbols,
];

fn options(length: usize, groups: &[CharacterGroup]) -> Options<'_> {
    Options {
        length,
        groups,
        exclude_ambiguous: false,
    }
}

#[test]
fn os_generator_respects_categories_exclusions_and_length() {
    for length in [12, DEFAULT_LENGTH, 128] {
        let password = generate(Options {
            exclude_ambiguous: true,
            ..options(length, ALL)
        })
        .expect("OS generator should succeed");
        let bytes = password.as_str().as_bytes();
        assert_eq!(bytes.len(), length);
        assert!(bytes.iter().any(u8::is_ascii_lowercase));
        assert!(bytes.iter().any(u8::is_ascii_uppercase));
        assert!(bytes.iter().any(u8::is_ascii_digit));
        assert!(bytes.iter().any(u8::is_ascii_punctuation));
        assert!(bytes.iter().all(|byte| !b"Il1O0o".contains(byte)));
    }
}

#[test]
fn invalid_options_are_rejected_before_requesting_entropy() {
    for constraint in [options(11, ALL), options(129, ALL), options(20, &[])] {
        assert_eq!(
            generate_with(constraint, || panic!("invalid options drew random data")).err(),
            Some(GenerateError::InvalidOptions),
        );
    }
}

#[test]
fn a_word_outside_the_unbiased_range_is_resampled() {
    let mut words = [u32::MAX].into_iter().chain(0..12);
    let password = generate_with(options(12, &[CharacterGroup::Digits]), || {
        Ok(words.next().expect("synthetic words exhausted"))
    })
    .unwrap();
    assert_eq!(password.as_str(), "012345678901");
    assert!(words.next().is_none());
}

#[test]
fn a_candidate_missing_a_required_group_is_discarded() {
    let groups = [
        CharacterGroup::Uppercase,
        CharacterGroup::Digits,
        CharacterGroup::Uppercase,
    ];
    let mut words = [0; 12].into_iter().chain([26]).chain([0; 11]);
    let password = generate_with(options(12, &groups), || {
        Ok(words.next().expect("synthetic words exhausted"))
    })
    .unwrap();
    assert_eq!(password.as_str(), "0AAAAAAAAAAA");
    assert!(words.next().is_none());
}

#[test]
fn entropy_failure_releases_no_partial_value() {
    let mut words = [Ok(0), Err(GenerateError::EntropyUnavailable)].into_iter();
    assert_eq!(
        generate_with(options(12, ALL), || words.next().unwrap()).err(),
        Some(GenerateError::EntropyUnavailable),
    );
}

#[test]
fn resampling_budget_is_bounded() {
    for (groups, word, upper_bound) in [
        (&[CharacterGroup::Digits][..], u32::MAX, 32),
        (
            &[CharacterGroup::Lowercase, CharacterGroup::Digits][..],
            0,
            3072,
        ),
    ] {
        let mut draws = 0;
        assert_eq!(
            generate_with(options(12, groups), || {
                draws += 1;
                assert!(draws <= upper_bound);
                Ok(word)
            })
            .err(),
            Some(GenerateError::AttemptLimit),
        );
        assert_eq!(draws, upper_bound);
    }
}
