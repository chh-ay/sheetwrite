//! The expected matches are those of the `regex-lite` crate, for patterns and
//! texts that Excel reads the same way. Where the two differ, the recorded
//! results of Excel are in `eval/excel_results_tests/text_date_tests.rs`.

use super::*;

/// A pattern, a text and its matches, `|` between two and `,` before each
/// group. A group that took no part is `-`.
type Case = (&'static str, &'static str, &'static str);

const MATCHES: &[Case] = &[
    ("ab|a", "abaab", "ab|a|ab"),
    ("a|ab", "abaab", "a|a|a"),
    ("a*", "baac", "|aa|"),
    ("a*?", "aa", "||"),
    ("a+?b?", "aaab", "a|a|ab"),
    ("(a|ab)(c|bcd)(d*)", "abcd", "abcd,a,bcd,"),
    ("(a*)(a*)", "aaa", "aaa,aaa,"),
    ("(?:(a)|(b)|c)+", "abc", "abc,a,b"),
    ("(a?)*b", "aab", "aab,a"),
    ("(|a)+", "aaa", ",|,|,|,"),
    ("(a{2}){1,2}?", "aaaaa", "aa,aa|aa,aa"),
    ("x{0}y", "xy", "y"),
    ("a{ 1 , 2 }", "aaa", "aa|a"),
    ("^b|a$", "a\nb\na", "a"),
    ("(?m)^b|a$", "a\nb\na", "a|b|a"),
    ("(?s).+", "a\nb", "a\nb"),
    (".+", "a\nb", "a|b"),
    (r"\Aa|a\z", "aba", "a|a"),
    (r"\bfoo\b", "foo food foo", "foo|foo"),
    (r"\B.", "ab c", "b"),
    ("[^a-c]+", "abcdef-a", "def-"),
    ("[]a]+", "a]b", "a]"),
    ("[a-]+", "a-b", "a-"),
    ("[[:alpha:]_]+", "ab_1c", "ab_|c"),
    ("[[:^digit:]]", "1a2", "a"),
    (r"[^\W\d]+", "12ab_3", "ab_"),
    (r"[\d-]+", "1-2a", "1-2"),
    (r"\d+(?:\.\d+)?", "3.14, 42.", "3.14|42"),
    (
        r"(?<year>\d{4})-(?P<month>\d\d)",
        "on 2024-05",
        "2024-05,2024,05",
    ),
    (r"\x61\x62\x{63}", "abc", "abc"),
    (r"\.\*", "a.*", ".*"),
    ("[é-ü]+", "aéüz", "éü"),
    (".", "é😀", "é|😀"),
    ("(?i)a(?-i)b", "ABAb", "Ab"),
    ("(?U)a+", "aaa", "a|a|a"),
    ("(?x) a b # note\n c", "abc", "abc"),
    ("a.*b|a", "aaa", "a|a|a"),
    (".*.*c", "abab", ""),
    ("(a+)+$", "aaab", ""),
    ("cat|car|dog|do", "dogs cars cat do", "dog|car|cat|do"),
    (r"(?:do|dog|dogs)\b", "dogs dog do", "dogs|dog|do"),
    (
        r"\b(jan|feb|mar)[a-z]* (\d+)",
        "feb 3, march 14, xjan 2",
        "feb 3,feb,3|march 14,mar,14",
    ),
    (
        "(a|(b)|c*|d)e",
        "ae be cce e de",
        "ae,a,-|be,b,b|cce,cc,-|e,,-|de,d,-",
    ),
    ("(?:|a|b)c", "ac c", "ac|c"),
    (r"(?:\ba|b\b|c)+", "ab ca bb", "ab|c|b"),
    ("(?:a{0}b|[cd]|e?f)+", "bcdeff a", "bcdeff"),
    ("((?:x|y|z)|.)*!", "xq!", "xq!,q"),
];

fn program(pattern: &str, ignores_case: bool) -> Program {
    compile(pattern, ignores_case, &mut 10_000).unwrap_or_else(|_| panic!("{pattern} is refused"))
}

fn matches(program: &Program, text: &str, detail: Detail) -> String {
    let group_count = if detail == Detail::Groups {
        program.group_count()
    } else {
        0
    };
    let mut search = Search::new(program, text, detail, 100_000);
    let mut shown = Vec::new();
    while let Some(found) = search.next_match().expect("the text is short") {
        let groups: Vec<&str> = (0..=group_count)
            .map(|index| found.group(index).unwrap_or("-"))
            .collect();
        shown.push(groups.join(","));
    }

    shown.join("|")
}

#[test]
fn patterns_match_as_in_regex_lite() {
    for &(pattern, text, expected) in MATCHES {
        assert_eq!(
            matches(&program(pattern, false), text, Detail::Groups),
            expected,
            "{pattern} in {text:?}"
        );
    }

    for (pattern, text, expected) in [
        ("DOG|cat", "dog CAT", "dog|CAT"),
        ("ab|CD|e", "AB cd E", "AB|cd|E"),
        ("[k-m]+", "KLmn", "KLm"),
    ] {
        assert_eq!(
            matches(&program(pattern, true), text, Detail::Groups),
            expected,
            "{pattern} in {text:?}, any case"
        );
    }
}

/// Less detail takes other ways through the search.
#[test]
fn less_detail_finds_the_same_matches() {
    for &(pattern, text, _) in MATCHES {
        let program = program(pattern, false);
        let mut search = Search::new(&program, text, Detail::Groups, 100_000);
        let mut places = Vec::new();
        while let Some(found) = search.next_match().expect("the text is short") {
            places.push(found.group(0).unwrap_or("-"));
        }

        assert_eq!(
            matches(&program, text, Detail::Place),
            places.join("|"),
            "{pattern} in {text:?}"
        );
        assert_eq!(
            Search::new(&program, text, Detail::Existence, 100_000)
                .has_match()
                .expect("the text is short"),
            !places.is_empty(),
            "{pattern} in {text:?}"
        );
    }
}

#[test]
fn faulty_unsupported_and_huge_patterns_are_refused() {
    for pattern in [
        "(",
        "a)",
        "[a",
        "[z-a]",
        "*a",
        "a**{",
        "a{2,1}",
        "a{65536}",
        "(?=a)",
        "(?<=a)b",
        r"(a)\1",
        r"\p{L}",
        "(?P<n>a)(?P<n>b)",
        r"\",
        "(?z)a",
        "(?R)a",
        "a**",
        "a*+a",
        "a{2}{3}",
        "^*a",
        r"\b+a",
        r"\b{start}a",
        r"\u0061",
        "(((a{100}){100}){100}){100}",
    ] {
        let mut steps_left = usize::MAX;
        let outcome = compile(pattern, false, &mut steps_left);

        assert!(matches!(outcome, Err(CompileError::Refused)), "{pattern}");
    }
}

/// `()` 15,000 times, and a way for each of 1,500 places: kept side by side,
/// their marks would take 180 MB.
#[test]
fn many_groups_do_not_fill_the_memory() {
    let program = compile(
        &format!("{}(?:a?){{1500}}b", "()".repeat(15_000)),
        false,
        &mut 100_000,
    );
    let program = program.expect("the pattern has 40,000 states");
    let text = "a".repeat(3_000) + "b";
    let mut search = Search::new(&program, &text, Detail::Groups, usize::MAX);

    assert!(search.next_match().is_err());
}

/// Every way of running out ends the search, and none takes a step more.
#[test]
fn a_search_ends_with_its_steps() {
    let text = "a".repeat(2_000);
    for pattern in [
        "a{300}[^a]|a{301}[^a]",
        "(a?){300}(a{1800}b|c)",
        "(a*)*(c|d$)",
    ] {
        let program = program(pattern, false);
        for detail in [Detail::Existence, Detail::Place, Detail::Groups] {
            for steps in [0, 1, 1_000, 20_000] {
                let mut search = Search::new(&program, &text, detail, steps);

                assert!(search.has_match().is_err(), "{pattern} with {steps} steps");
                assert_eq!(search.steps_left(), 0, "{pattern} with {steps} steps");
            }
        }
    }
}
