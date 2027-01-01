use crate::{
    AlgorithmName, Base64Text, LegacyHash, PasswordCheck, PasswordCheckFault, PasswordHash,
    PasswordStep, RoundCount,
};

const SALT: &str = "MDEyMzQ1Njc4OWFiY2RlZg==";
const HASH_AFTER_0_ROUNDS: &str =
    "vy+HU0iAoooS4hxhzZvVlnQzvJuBqiZweEWHtIFylwJX4wTkrMwOPiu9BWmg+dUaItP8V39h7qfn5qIhCBS3ZA==";
const HASH_AFTER_20_ROUNDS: &str =
    "N+9k4NsNFFoMK5JmVqZKRxuEofK+UXjM9swdiEbGzgSHK1FjjImZtcIbsTJ7sr/XwFP37qBkdzX8Ih2ULlyOcA==";

fn check(algorithm: &str, salt: &str, hash: &str, round_count: u32) -> PasswordCheck {
    PasswordCheck::Hash(PasswordHash {
        algorithm: AlgorithmName::new(algorithm).unwrap(),
        salt: Base64Text::new(salt).unwrap(),
        hash: Base64Text::new(hash).unwrap(),
        round_count: RoundCount::new(round_count).unwrap(),
    })
}

fn answer(check: &PasswordCheck, password: &str, step: u32) -> PasswordStep {
    let mut attempt = check.attempt(password).ok().unwrap();
    loop {
        let answer = attempt.advance(step);
        if answer != PasswordStep::Unfinished {
            return answer;
        }
    }
}

/// Excel saved a sheet with `test`, one with `ä€😀`, and a workbook's structure
/// with `test`.
#[test]
fn knows_the_passwords_of_files_from_excel() {
    let sheet = check(
        "SHA-512",
        "yMB2Q9zAHNa9D7RMbusIxg==",
        "BzCkbn4x/mMZ3M8Z37Ils5RsfymVXgVBp/ZywwAI466z8sBZfFPxKykYNVAfpvRJpf3iEC73psEvxvvqJXMo0Q==",
        100_000,
    );
    let sheet_with_other_letters = check(
        "SHA-512",
        "xBye2L8no8f6y6pKy6I+Cw==",
        "6Y6zeypZ93foNEXl+tCW+qsl+tUyhM+2a8yHmuMlTSB+wL3fYMDy8wJ7xrxmAZnSZUdRMRfJ4kmVsci4CEHlww==",
        100_000,
    );
    let structure = check(
        "SHA-512",
        "xrbeS7JrDBl/KhOTDr77aw==",
        "bZ+CcRrbhFEF5ftqALl3JSC4LwvrDrWzAYNEL4ZFXutS9kYGAq+TPQaUDeG/CFPqDK3VbD7L0f3YXIe8vFMHbA==",
        100_000,
    );

    for (check, right, wrong) in [
        (sheet, "test", "Test"),
        (sheet_with_other_letters, "ä€😀", "a€😀"),
        (structure, "test", "Test"),
    ] {
        assert_eq!(answer(&check, right, 100_000), PasswordStep::Right);
        assert_eq!(answer(&check, wrong, 100_000), PasswordStep::Wrong);
    }
}

/// The hashes that Excel writes into files of its old form.
#[test]
fn knows_the_passwords_of_old_files_from_excel() {
    for (password, hash) in [
        ("test", 0xCBEB),
        ("ä", 0xCF82),
        ("€", 0xCF4A),
        ("😀", 0xCECB),
        ("ł", 0xCE34),
        ("abcdefghijklmnopqrst", 0xCDA3),
    ] {
        let check = PasswordCheck::LegacyHash(LegacyHash::new(hash).unwrap());
        assert_eq!(answer(&check, password, 0), PasswordStep::Right);
        assert_eq!(answer(&check, "Test", 0), PasswordStep::Wrong);
        assert_eq!(answer(&check, "", 0), PasswordStep::Wrong);
    }
}

#[test]
fn steps_of_any_size_give_the_same_answer() {
    let check = check("SHA-512", SALT, HASH_AFTER_20_ROUNDS, 20);

    for step in [1, 7, 20, u32::MAX] {
        assert_eq!(answer(&check, "test", step), PasswordStep::Right);
        for wrong in ["Test", "", "ä€😀"] {
            assert_eq!(answer(&check, wrong, step), PasswordStep::Wrong);
        }
    }

    let mut attempt = check.attempt("test").ok().unwrap();
    assert_eq!(attempt.advance(19), PasswordStep::Unfinished);
    assert_eq!(attempt.advance(0), PasswordStep::Unfinished);
    assert_eq!(attempt.advance(1), PasswordStep::Right);
    assert_eq!(attempt.advance(1), PasswordStep::Right);
}

#[test]
fn a_file_can_ask_for_no_rounds() {
    let check = check("SHA-512", SALT, HASH_AFTER_0_ROUNDS, 0);
    assert_eq!(answer(&check, "test", 0), PasswordStep::Right);
    assert_eq!(answer(&check, "Test", 0), PasswordStep::Wrong);
}

#[test]
fn an_entry_that_cannot_be_checked_is_not_a_wrong_password() {
    let fault = |check: PasswordCheck| check.attempt("test").err();

    for (salt, hash) in [
        ("", HASH_AFTER_0_ROUNDS),
        (SALT, ""),
        (SALT, SALT),
        (SALT, &HASH_AFTER_0_ROUNDS[..84]),
    ] {
        let damaged = check("SHA-512", salt, hash, 0);
        assert_eq!(fault(damaged), Some(PasswordCheckFault::Damaged));
    }

    for algorithm in ["SHA-1", "SHA-256", "MD5"] {
        let unsupported = check(algorithm, SALT, HASH_AFTER_0_ROUNDS, 0);
        assert_eq!(
            fault(unsupported),
            Some(PasswordCheckFault::UnsupportedAlgorithm)
        );
    }
}
