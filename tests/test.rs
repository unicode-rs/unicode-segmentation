// Copyright 2012-2015 The Rust Project Developers. See the COPYRIGHT
// file at the top-level directory of this distribution and at
// http://rust-lang.org/COPYRIGHT.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// http://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or http://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use quickcheck::quickcheck;
use unicode_segmentation::UnicodeSegmentation;

#[rustfmt::skip]
mod testdata;

#[test]
fn test_graphemes() {
    use crate::testdata::{TEST_DIFF, TEST_SAME};

    pub const EXTRA_DIFF: &[(&str, &[&str], &[&str])] = &[
        // Official test suite doesn't include two Prepend chars between two other chars.
        (
            "\u{20}\u{600}\u{600}\u{20}",
            &["\u{20}", "\u{600}\u{600}\u{20}"],
            &["\u{20}", "\u{600}", "\u{600}", "\u{20}"],
        ),
        // Test for Prepend followed by two Any chars
        (
            "\u{600}\u{20}\u{20}",
            &["\u{600}\u{20}", "\u{20}"],
            &["\u{600}", "\u{20}", "\u{20}"],
        ),
        // GB9c (Unicode 18): Linker + Extend + Consonant → no break (extended), break (legacy)
        // U+093C is GC_Extend, so GB9 joins it to the linker even in legacy
        (
            "\u{94d}\u{93c}\u{915}",
            &["\u{94d}\u{93c}\u{915}"],
            &["\u{94d}\u{93c}", "\u{915}"],
        ),
    ];

    pub const EXTRA_SAME: &[(&str, &[&str])] = &[
        // family emoji (more than two emoji joined by ZWJ)
        (
            "\u{1f468}\u{200d}\u{1f467}\u{200d}\u{1f466}",
            &["\u{1f468}\u{200d}\u{1f467}\u{200d}\u{1f466}"],
        ),
        // cartwheel emoji followed by two fitzpatrick skin tone modifiers
        // (test case from issue #19)
        (
            "\u{1F938}\u{1F3FE}\u{1F3FE}",
            &["\u{1F938}\u{1F3FE}\u{1F3FE}"],
        ),
        // GB4 and GB5 come before GB9b, so a Prepend does not join to a
        // following Control, CR or LF. ARABIC END OF AYAH is Prepend.
        ("\u{06DD}\r", &["\u{06DD}", "\r"]),
        ("\u{06DD}\n", &["\u{06DD}", "\n"]),
        ("\u{06DD}\u{0000}", &["\u{06DD}", "\u{0000}"]),
        // ARABIC NUMBER SIGN, the other Prepend used in these tests
        ("\u{0600}\r", &["\u{0600}", "\r"]),
    ];

    for &(s, g) in TEST_SAME.iter().chain(EXTRA_SAME) {
        // test forward iterator
        let our_extended: Vec<_> = UnicodeSegmentation::graphemes(s, true).collect();
        let our_legacy: Vec<_> = UnicodeSegmentation::graphemes(s, false).collect();
        assert_eq!(our_extended, g, "{s:?} extended");
        assert_eq!(our_legacy, g, "{s:?} legacy");

        // test reverse iterator
        assert!(UnicodeSegmentation::graphemes(s, true)
            .rev()
            .eq(g.iter().rev().cloned()));
        assert!(UnicodeSegmentation::graphemes(s, false)
            .rev()
            .eq(g.iter().rev().cloned()));
    }

    for &(s, gt, gf) in TEST_DIFF.iter().chain(EXTRA_DIFF) {
        // test forward iterator
        assert!(UnicodeSegmentation::graphemes(s, true).eq(gt.iter().cloned()));
        assert!(UnicodeSegmentation::graphemes(s, false).eq(gf.iter().cloned()));

        // test reverse iterator
        assert!(UnicodeSegmentation::graphemes(s, true)
            .rev()
            .eq(gt.iter().rev().cloned()));
        assert!(UnicodeSegmentation::graphemes(s, false)
            .rev()
            .eq(gf.iter().rev().cloned()));
    }

    // test the indices iterators
    let s = "a̐éö̲\r\n";
    let gr_inds = UnicodeSegmentation::grapheme_indices(s, true).collect::<Vec<(usize, &str)>>();
    let b: &[_] = &[(0, "a̐"), (3, "é"), (6, "ö̲"), (11, "\r\n")];
    assert_eq!(gr_inds, b);
    let gr_inds = UnicodeSegmentation::grapheme_indices(s, true)
        .rev()
        .collect::<Vec<(usize, &str)>>();
    let b: &[_] = &[(11, "\r\n"), (6, "ö̲"), (3, "é"), (0, "a̐")];
    assert_eq!(gr_inds, b);
    let mut gr_inds_iter = UnicodeSegmentation::grapheme_indices(s, true);
    {
        let gr_inds = gr_inds_iter.by_ref();
        let e1 = gr_inds.size_hint();
        assert_eq!(e1, (1, Some(13)));
        let c = gr_inds.count();
        assert_eq!(c, 4);
    }
    let e2 = gr_inds_iter.size_hint();
    assert_eq!(e2, (0, Some(0)));

    // make sure the reverse iterator does the right thing with "\n" at beginning of string
    let s = "\n\r\n\r";
    let gr = UnicodeSegmentation::graphemes(s, true)
        .rev()
        .collect::<Vec<&str>>();
    let b: &[_] = &["\r", "\r\n", "\n"];
    assert_eq!(gr, b);
}

// The `graphemes` iterator sees the whole string at once, so it always had these
// right. `GraphemeCursor` answers the same question one chunk at a time, and
// `provide_context` applied GB9b directly on a trailing Prepend without checking
// whether GB4 or GB5 had already decided the boundary. Feeding the input one
// codepoint at a time is the smallest way to reach that path.
#[test]
fn test_grapheme_cursor_chunked_matches_iterator() {
    use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

    const CASES: &[&str] = &[
        "\u{06DD}\r",
        "\u{06DD}\n",
        "\u{06DD}\u{0000}",
        "\u{0600}\r",
        "\u{0600}a",
        "a\u{06DD}\r",
    ];

    for &s in CASES {
        for is_extended in [true, false] {
            // Prepend is only joined in extended mode, so the expected
            // boundaries have to come from the matching iterator.
            let expected: Vec<usize> = std::iter::once(0)
                .chain(
                    UnicodeSegmentation::grapheme_indices(s, is_extended).map(|(i, g)| i + g.len()),
                )
                .collect();

            for (offset, _) in s.char_indices().skip(1) {
                let mut cursor = GraphemeCursor::new(offset, s.len(), is_extended);
                let boundary = loop {
                    match cursor.is_boundary(&s[offset..], offset) {
                        Ok(b) => break b,
                        Err(GraphemeIncomplete::PreContext(n)) => {
                            cursor.provide_context(&s[..n], 0);
                        }
                        Err(e) => panic!("{:?} at {}: unexpected {:?}", s, offset, e),
                    }
                };
                assert_eq!(
                    boundary,
                    expected.contains(&offset),
                    "{s:?} extended={is_extended} offset={offset}"
                );
            }
        }
    }
}

// `Graphemes` splits pairs of ASCII bytes without the full cursor machinery.
// Check it against `GraphemeCursor` (which never takes that shortcut) around
// the cases where an ASCII byte does not end a grapheme.
#[test]
fn test_graphemes_ascii_fast_path() {
    use unicode_segmentation::GraphemeCursor;

    const CASES: &[&str] = &[
        "ab\r\ncd\r\n",
        "\r\r\n\n\r",
        "a\u{301}bc",
        "ab\u{200d}cd",
        "xy\u{200d}\u{1F600}z",
        "ab\u{1F3FB}c",
        "a\u{94d}\u{915}b",
        "ab\u{1F1FA}\u{1F1F8}\u{1F1FA}cd",
        "\u{600}ab\u{903}c",
        "hello, world!\tfoo\u{7f}bar\0",
    ];

    for &s in CASES {
        for is_extended in [true, false] {
            let mut cursor = GraphemeCursor::new(0, s.len(), is_extended);
            let mut expected = Vec::new();
            let mut start = 0;
            while let Some(end) = cursor.next_boundary(s, 0).unwrap() {
                expected.push(&s[start..end]);
                start = end;
            }

            assert_eq!(s.graphemes(is_extended).count(), expected.len());
            let fwd: Vec<_> = s.graphemes(is_extended).collect();
            assert_eq!(fwd, expected, "{s:?} extended={is_extended}");
            let mut rev: Vec<_> = s.graphemes(is_extended).rev().collect();
            rev.reverse();
            assert_eq!(rev, expected, "{s:?} extended={is_extended}");

            // Alternate ends so both cursors interleave.
            let mut iter = s.graphemes(is_extended);
            let (mut front, mut back) = (0, expected.len());
            while front < back {
                if (front + back) % 2 == 0 {
                    assert_eq!(iter.next(), Some(expected[front]));
                    front += 1;
                } else {
                    back -= 1;
                    assert_eq!(iter.next_back(), Some(expected[back]));
                }
                assert_eq!(iter.as_str(), expected[front..back].concat());
            }
            assert_eq!(iter.next(), None);
            assert_eq!(iter.next_back(), None);
        }
    }

    assert_eq!(
        "a\u{301}b\r\n".graphemes(true).collect::<Vec<_>>(),
        ["a\u{301}", "b", "\r\n"]
    );
}

#[test]
fn test_count_remaining_graphemes() {
    for extended in [false, true] {
        let mut iter = "世界a\r\nb🌍".graphemes(extended);
        assert_eq!(iter.next(), Some("世"));
        assert_eq!(iter.next_back(), Some("🌍"));
        assert_eq!(iter.clone().count(), 4);
        assert_eq!(iter.next(), Some("界"));
        assert_eq!(iter.clone().count(), 3);
        assert_eq!(iter.next_back(), Some("b"));
        assert_eq!(iter.next(), Some("a"));
        assert_eq!(iter.clone().count(), 1);
        assert_eq!(iter.next(), Some("\r\n"));
        assert_eq!(iter.count(), 0);
    }
}

// Verify that `GraphemeCursor` chunked mode matches the `Graphemes` iterator
// for GB9c (Indic conjunct break) sequences, especially when the linker,
// extends, or consonant fall on chunk boundaries.
#[test]
fn test_grapheme_cursor_incb_consonant_chunked() {
    use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

    // U+094D = Virama (Linker, 3 bytes), U+0915 = Ka (Consonant, 3 bytes)
    // U+093f = VowelSignI (Extend, 3 bytes)
    const CASES: &[&str] = &[
        "\u{94d}\u{915}",        // Linker + Consonant
        "\u{94d}\u{93c}\u{915}", // Linker + Extend + Consonant
        "\u{1cf5}\u{995}",       // Vedic Jihvamuliya + Consonant (Unicode 18)
        "\u{1cf6}\u{9aa}",       // Vedic Upadhmaniya + Consonant (Unicode 18)
        "\u{11a3a}\u{11a0b}",    // Zanabazar Square + Consonant (Unicode 18)
    ];

    for &s in CASES {
        for is_extended in [true, false] {
            let expected: Vec<usize> = std::iter::once(0)
                .chain(
                    UnicodeSegmentation::grapheme_indices(s, is_extended).map(|(i, g)| i + g.len()),
                )
                .collect();

            for (offset, _) in s.char_indices().skip(1) {
                let mut cursor = GraphemeCursor::new(offset, s.len(), is_extended);
                let boundary = loop {
                    match cursor.is_boundary(&s[offset..], offset) {
                        Ok(b) => break b,
                        Err(GraphemeIncomplete::PreContext(n)) => {
                            cursor.provide_context(&s[..n], 0);
                        }
                        Err(e) => panic!("{:?} at {}: unexpected {:?}", s, offset, e),
                    }
                };
                assert_eq!(
                    boundary,
                    expected.contains(&offset),
                    "{s:?} extended={is_extended} offset={offset}"
                );
            }
        }
    }
}

#[test]
fn test_reverse_regional_indicator_runs() {
    let s = format!("🇦🇧🇨 {}", "🇩🇪".repeat(4096));
    let mut words = s.split_word_bounds();
    assert_eq!(words.next_back(), Some("🇩🇪"));
    assert_eq!(words.next(), Some("🇦🇧"));
    assert_eq!(words.next(), Some("🇨"));
    assert_eq!(words.next(), Some(" "));
    assert_eq!(words.next(), Some("🇩🇪"));
    for _ in 0..4094 {
        assert_eq!(words.next_back(), Some("🇩🇪"));
    }
    assert_eq!(words.next_back(), None);
}

#[test]
fn test_words() {
    use crate::testdata::TEST_WORD;

    // Unicode's official tests don't really test longer chains of flag emoji
    const EXTRA_TESTS: &[(&str, &[&str])] = &[
        (
            "🇦\u{301}🇧🇨\u{200d}🇩\u{ad}🇪 🇦🇧🇨🇩",
            &["🇦\u{301}🇧", "🇨\u{200d}🇩\u{ad}", "🇪", " ", "🇦🇧", "🇨🇩"],
        ),
        (
            "🇦🇫🇦🇽🇦🇱🇩🇿🇦🇸🇦🇩🇦🇴",
            &["🇦🇫", "🇦🇽", "🇦🇱", "🇩🇿", "🇦🇸", "🇦🇩", "🇦🇴"],
        ),
        ("🇦🇫🇦🇽🇦🇱🇩🇿🇦🇸🇦🇩🇦", &["🇦🇫", "🇦🇽", "🇦🇱", "🇩🇿", "🇦🇸", "🇦🇩", "🇦"]),
        (
            "🇦a🇫🇦🇽a🇦🇱🇩🇿🇦🇸🇦🇩🇦",
            &["🇦", "a", "🇫🇦", "🇽", "a", "🇦🇱", "🇩🇿", "🇦🇸", "🇦🇩", "🇦"],
        ),
        (
            "\u{1f468}\u{200d}\u{1f468}\u{200d}\u{1f466}",
            &["\u{1f468}\u{200d}\u{1f468}\u{200d}\u{1f466}"],
        ),
        ("😌👎🏼", &["😌", "👎🏼"]),
        // WB6/WB7, WB7b/WB7c and WB11/WB12 need a letter or digit after the
        // MidLetter/MidNum character, not ZWJ + emoji
        ("a.\u{200d}\u{1f44d}", &["a", ".\u{200d}\u{1f44d}"]),
        (
            "\u{5d0}\"\u{200d}\u{1f44d}",
            &["\u{5d0}", "\"\u{200d}\u{1f44d}"],
        ),
        ("1,\u{200d}\u{1f44d}", &["1", ",\u{200d}\u{1f44d}"]),
        // U+24C2 (Ⓜ) is both Extended_Pictographic (WB3c) and ALetter (WB5/WB6/WB7)
        ("\u{200d}\u{24c2}a", &["\u{200d}\u{24c2}a"]),
        ("a.\u{200d}\u{24c2}", &["a.\u{200d}\u{24c2}"]),
        ("1,\u{200d}\u{24c2}", &["1", ",\u{200d}\u{24c2}"]),
        ("!\u{200d}\u{24c2}", &["!\u{200d}\u{24c2}"]),
        ("!:\u{200d}\u{24c2}", &["!", ":\u{200d}\u{24c2}"]),
        // WB3d joins adjacent spaces even if WB4 skipped a variation selector later.
        ("  \u{200d}ℹ\u{fe0f}nfo", &["  \u{200d}ℹ\u{fe0f}nfo"]),
        (" \u{301}  ", &[" \u{301}", "  "]),
        // perhaps wrong, spaces should not be included?
        ("hello world", &["hello", " ", "world"]),
        ("🇨🇦🇨🇭🇿🇲🇿 hi", &["🇨🇦", "🇨🇭", "🇿🇲", "🇿", " ", "hi"]),
    ];
    for &(s, w) in TEST_WORD.iter().chain(EXTRA_TESTS.iter()) {
        macro_rules! assert_ {
            ($test:expr, $exp:expr, $name:expr) => {
                // collect into vector for better diagnostics in failure case
                let testing = $test.collect::<Vec<_>>();
                let expected = $exp.collect::<Vec<_>>();
                assert_eq!(
                    testing, expected,
                    "{} test for testcase ({:?}, {:?}) failed.",
                    $name, s, w
                )
            };
        }
        // test forward iterator
        assert_!(
            s.split_word_bounds(),
            w.iter().cloned(),
            "Forward word boundaries"
        );

        // test reverse iterator
        assert_!(
            s.split_word_bounds().rev(),
            w.iter().rev().cloned(),
            "Reverse word boundaries"
        );

        // generate offsets from word string lengths
        let mut indices = vec![0];
        for i in w.iter().cloned().map(|s| s.len()).scan(0, |t, n| {
            *t += n;
            Some(*t)
        }) {
            indices.push(i);
        }
        indices.pop();
        let indices = indices;

        // test forward indices iterator
        assert_!(
            s.split_word_bound_indices().map(|(l, _)| l),
            indices.iter().cloned(),
            "Forward word indices"
        );

        // test backward indices iterator
        assert_!(
            s.split_word_bound_indices().rev().map(|(l, _)| l),
            indices.iter().rev().cloned(),
            "Reverse word indices"
        );
    }
}

#[test]
fn test_word_bounds_resume_matches_fresh_iterator() {
    use crate::testdata::TEST_WORD;

    // The iterator may keep the category of a character it had to look at past a
    // boundary. Whatever it keeps, it must go on like a new iterator over the rest.
    let extra = [
        "\u{4e00}\u{4e01}\u{3001}a\u{3042}\u{308}\u{3044}\u{200d}\u{2764}",
        "!\r\n?\u{ad}!\u{1f1e6}\u{1f1e7}!\u{200d}\u{24c2}.a.1",
        "\u{4e00}  \u{4e00}\u{5d0}\u{4e00}'\u{4e00}\u{30ab}\u{4e00}_",
    ];
    for s in TEST_WORD.iter().map(|&(s, _)| s).chain(extra) {
        for ends in 0..3 {
            let mut iter = s.split_word_bounds();
            for step in 0.. {
                let next = match ends {
                    0 => iter.next(),
                    1 if step % 2 == 0 => iter.next(),
                    _ if step % 3 == 0 => iter.next(),
                    _ => iter.next_back(),
                };
                if next.is_none() {
                    break;
                }
                let rest = iter.as_str();
                assert!(
                    iter.clone().eq(rest.split_word_bounds()),
                    "forward from {:?} in {:?}",
                    rest,
                    s
                );
            }
        }
    }
}

#[test]
fn test_sentences() {
    use crate::testdata::TEST_SENTENCE;

    const EXTRA_TESTS: &[(&str, &[&str])] = &[
        (".)a", &[".)a"]),
        (".)A", &[".)", "A"]),
        (".)1a", &[".)1a"]),
        (".)1A", &[".)", "1A"]),
        (".)1A.)1a", &[".)", "1A.)1a"]),
        (". . . a", &[". . . a"]),
        (". . . A", &[". . . ", "A"]),
        ("..a", &["..a"]),
        ("..A", &["..", "A"]),
        (".)\u{0300}a", &[".)\u{0300}a"]),
        (".)\u{0300}A", &[".)\u{0300}", "A"]),
        (".»»a", &[".»»a"]),
        (".\u{201d}\u{201d}\u{00e9}", &[".\u{201d}\u{201d}\u{00e9}"]),
        (
            ".\u{201d}\u{201d}\u{00c9}",
            &[".\u{201d}\u{201d}", "\u{00c9}"],
        ),
        (".) \u{0300} 1 , a", &[".) \u{0300} 1 , a"]),
        (".) \u{0300} 1 , A", &[".) \u{0300} ", "1 , A"]),
    ];

    for &(s, w) in TEST_SENTENCE.iter().chain(EXTRA_TESTS.iter()) {
        macro_rules! assert_ {
            ($test:expr, $exp:expr, $name:expr) => {
                // collect into vector for better diagnostics in failure case
                let testing = $test.collect::<Vec<_>>();
                let expected = $exp.collect::<Vec<_>>();
                assert_eq!(
                    testing, expected,
                    "{} test for testcase ({:?}, {:?}) failed.",
                    $name, s, w
                )
            };
        }

        assert_!(
            s.split_sentence_bounds(),
            w.iter().cloned(),
            "Forward sentence boundaries"
        );
    }
}

#[test]
fn test_sentence_sb8_linear() {
    let n = 32_768;

    let only_close = format!(".{}", ")".repeat(n));
    assert_eq!(
        only_close.split_sentence_bounds().collect::<Vec<_>>(),
        vec![only_close.as_str()]
    );
    assert_eq!(only_close.unicode_sentences().count(), 0);

    let close_then_lower = format!("{only_close}a");
    assert_eq!(
        close_then_lower.split_sentence_bounds().collect::<Vec<_>>(),
        vec![close_then_lower.as_str()]
    );
    assert_eq!(close_then_lower.unicode_sentences().count(), 1);

    let close_then_upper = format!("{only_close}A");
    assert_eq!(
        close_then_upper.split_sentence_bounds().collect::<Vec<_>>(),
        vec![&close_then_upper[..n + 1], "A"]
    );

    let sp_then_lower = format!(".{}a", " ".repeat(n));
    assert_eq!(
        sp_then_lower.split_sentence_bounds().collect::<Vec<_>>(),
        vec![sp_then_lower.as_str()]
    );

    let sp_then_upper = format!(".{}A", " ".repeat(n));
    assert_eq!(
        sp_then_upper.split_sentence_bounds().collect::<Vec<_>>(),
        vec![&sp_then_upper[..n + 1], "A"]
    );

    let half = 16_384;
    let mixed = format!(
        ".{}{}{}",
        ")".repeat(half),
        " ".repeat(half),
        "1".repeat(half)
    );

    let mixed_lower = format!("{mixed}a");
    assert_eq!(
        mixed_lower.split_sentence_bounds().collect::<Vec<_>>(),
        vec![mixed_lower.as_str()]
    );

    let mixed_upper = format!("{mixed}A");
    assert_eq!(
        mixed_upper.split_sentence_bounds().collect::<Vec<_>>(),
        vec![&mixed_upper[..1 + 2 * half], &mixed_upper[1 + 2 * half..]]
    );

    let multibyte = format!(
        ".{}{}",
        "\u{201d}\u{0300}".repeat(5_000),
        "\u{3000}".repeat(5_000)
    );
    let multibyte_lower = format!("{multibyte}\u{00e9}");
    assert_eq!(
        multibyte_lower.split_sentence_bounds().collect::<Vec<_>>(),
        vec![multibyte_lower.as_str()]
    );

    let multibyte_upper = format!("{multibyte}\u{00c9}");
    assert_eq!(
        multibyte_upper.split_sentence_bounds().collect::<Vec<_>>(),
        vec![&multibyte_upper[..multibyte.len()], "\u{00c9}"]
    );
}

quickcheck! {
    fn quickcheck_forward_reverse_graphemes_extended(s: String) -> bool {
        let a = s.graphemes(true).collect::<Vec<_>>();
        let mut b = s.graphemes(true).rev().collect::<Vec<_>>();
        b.reverse();
        a == b
    }

    fn quickcheck_forward_reverse_graphemes_legacy(s: String) -> bool {
        let a = s.graphemes(false).collect::<Vec<_>>();
        let mut b = s.graphemes(false).rev().collect::<Vec<_>>();
        b.reverse();
        a == b
    }

    fn quickcheck_join_graphemes(s: String) -> bool {
        let a = s.graphemes(true).collect::<String>();
        let b = s.graphemes(false).collect::<String>();
        a == s && b == s
    }

    fn quickcheck_forward_reverse_words(s: String) -> bool {
        let a = s.split_word_bounds().collect::<Vec<_>>();
        let mut b = s.split_word_bounds().rev().collect::<Vec<_>>();
        b.reverse();
        a == b
    }

    fn quickcheck_join_words(s: String) -> bool {
        let a = s.split_word_bounds().collect::<String>();
        a == s
    }
}

/// `Iterator::size_hint` must not panic, must report a lower bound no greater
/// than its upper bound, and both must bracket the number of items the iterator
/// has left at every step. This drives every public iterator of the crate over a
/// corpus that leads with the empty string, which is the input on which a bound
/// computed by subtraction underflows.
#[test]
fn test_size_hint_is_a_valid_bound() {
    use crate::testdata::{TEST_SAME, TEST_SENTENCE, TEST_WORD};

    fn check<I: Iterator>(label: &str, s: &str, mut it: I, count: usize) {
        for left in (0..=count).rev() {
            let (lo, hi) = it.size_hint();
            assert!(
                lo <= left,
                "{}: size_hint lower {} exceeds the {} items left on {:?}",
                label,
                lo,
                left,
                s
            );
            if let Some(hi) = hi {
                assert!(
                    lo <= hi,
                    "{}: size_hint lower {} exceeds upper {} on {:?}",
                    label,
                    lo,
                    hi,
                    s
                );
                assert!(
                    left <= hi,
                    "{}: the {} items left exceed size_hint upper {} on {:?}",
                    label,
                    left,
                    hi,
                    s
                );
            }
            it.next();
        }
    }

    macro_rules! check {
        ($label:expr, $s:expr, $mk:expr) => {{
            let mk = $mk;
            let count = mk().count();
            check($label, $s, mk(), count);
        }};
    }

    let corpus = [
        "",
        " ",
        "a",
        "ab",
        "\r\n",
        "0",
        "\u{1f600}",
        "Mr. Fox jumped. [...] The dog was too lazy.",
    ]
    .iter()
    .copied()
    .chain(TEST_SAME.iter().map(|&(s, _)| s))
    .chain(TEST_WORD.iter().map(|&(s, _)| s))
    .chain(TEST_SENTENCE.iter().map(|&(s, _)| s));

    for s in corpus {
        check!("graphemes(true)", s, || s.graphemes(true));
        check!("graphemes(false)", s, || s.graphemes(false));
        check!("grapheme_indices(true)", s, || s.grapheme_indices(true));
        check!("split_word_bounds", s, || s.split_word_bounds());
        check!("split_word_bound_indices", s, || s
            .split_word_bound_indices());
        check!("unicode_words", s, || s.unicode_words());
        check!("unicode_word_indices", s, || s.unicode_word_indices());
        check!("split_sentence_bounds", s, || s.split_sentence_bounds());
        check!("split_sentence_bound_indices", s, || s
            .split_sentence_bound_indices());
        check!("unicode_sentences", s, || s.unicode_sentences());
    }
}

#[test]
fn test_sentence_size_hint_after_next() {
    let mut sentences = "Hi. There.".split_sentence_bounds();
    assert_eq!(sentences.size_hint(), (1, Some(10)));
    assert_eq!(sentences.next(), Some("Hi. "));
    assert_eq!(sentences.size_hint(), (1, Some(6)));
    assert_eq!(sentences.next(), Some("There."));
    assert_eq!(sentences.size_hint(), (0, Some(1)));
}
