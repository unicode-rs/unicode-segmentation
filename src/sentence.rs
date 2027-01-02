// Copyright 2012-2014 The Rust Project Developers. See the COPYRIGHT
// file at the top-level directory of this distribution and at
// http://rust-lang.org/COPYRIGHT.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// http://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or http://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use core::iter::{Filter, FusedIterator};

// All of the logic for forward iteration over sentences
mod fwd {
    use crate::tables::sentence::SentenceCat;
    use core::cmp;

    // Describe a parsed part of source string as described in this table:
    // https://unicode.org/reports/tr29/#Default_Sentence_Boundaries
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum StatePart {
        Sot,
        Eot,
        Other,
        CR,
        LF,
        Sep,
        ATerm,
        UpperLower,
        ClosePlus,
        SpPlus,
        STerm,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct SentenceBreaksState(pub [StatePart; 4]);

    const INITIAL_STATE: SentenceBreaksState = SentenceBreaksState([
        StatePart::Sot,
        StatePart::Sot,
        StatePart::Sot,
        StatePart::Sot,
    ]);

    #[derive(Debug, Clone)]
    pub struct SentenceBreaks<'a> {
        pub string: &'a str,
        pos: usize,
        state: SentenceBreaksState,
        // Exclusive byte end offset and outcome of the most recent SB8 forward
        // lookahead. For every char boundary `p` in `pos..sb8_cache_end`, the
        // char at `p` is skipped by SB8 and the lookahead result is
        // `sb8_cache_result`.
        sb8_cache_end: usize,
        sb8_cache_result: bool,
    }

    impl SentenceBreaksState {
        // Attempt to advance the internal state by one part
        // Whitespace and some punctutation will be collapsed
        fn next(&self, cat: SentenceCat) -> SentenceBreaksState {
            let &SentenceBreaksState(parts) = self;
            let parts = match (parts[3], cat) {
                (StatePart::ClosePlus, SentenceCat::SC_Close) => parts,
                (StatePart::SpPlus, SentenceCat::SC_Sp) => parts,
                _ => [
                    parts[1],
                    parts[2],
                    parts[3],
                    match cat {
                        SentenceCat::SC_CR => StatePart::CR,
                        SentenceCat::SC_LF => StatePart::LF,
                        SentenceCat::SC_Sep => StatePart::Sep,
                        SentenceCat::SC_ATerm => StatePart::ATerm,
                        SentenceCat::SC_Upper | SentenceCat::SC_Lower => StatePart::UpperLower,
                        SentenceCat::SC_Close => StatePart::ClosePlus,
                        SentenceCat::SC_Sp => StatePart::SpPlus,
                        SentenceCat::SC_STerm => StatePart::STerm,
                        _ => StatePart::Other,
                    },
                ],
            };
            SentenceBreaksState(parts)
        }

        fn end(&self) -> SentenceBreaksState {
            let &SentenceBreaksState(parts) = self;
            SentenceBreaksState([parts[1], parts[2], parts[3], StatePart::Eot])
        }

        // Helper function to check if state head matches a single `StatePart`
        fn match1(&self, part: StatePart) -> bool {
            let &SentenceBreaksState(parts) = self;
            part == parts[3]
        }

        // Helper function to check if first two `StateParts` in state match
        // the given two
        fn match2(&self, part1: StatePart, part2: StatePart) -> bool {
            let &SentenceBreaksState(parts) = self;
            part1 == parts[2] && part2 == parts[3]
        }
    }

    // Classify a character for SB8's
    // `( ¬(OLetter | Upper | Lower | ParaSep | SATerm) )* Lower`:
    // `Some(true)` for `Lower`, `Some(false)` for the other terminating
    // categories, and `None` for characters skipped by the lookahead.
    #[inline]
    fn sb8_lookahead(cat: SentenceCat) -> Option<bool> {
        use crate::tables::sentence as se;

        match cat {
            se::SC_Lower => Some(true),
            se::SC_OLetter
            | se::SC_Upper
            | se::SC_Sep
            | se::SC_CR
            | se::SC_LF
            | se::SC_STerm
            | se::SC_ATerm => Some(false),
            _ => None,
        }
    }

    impl<'a> SentenceBreaks<'a> {
        // https://unicode.org/reports/tr29/#SB8
        fn match_sb8(
            &mut self,
            state: &SentenceBreaksState,
            pos: usize,
            next_cat: SentenceCat,
        ) -> bool {
            let &SentenceBreaksState(parts) = state;
            let mut idx = if parts[3] == StatePart::SpPlus { 2 } else { 3 };
            if parts[idx] == StatePart::ClosePlus {
                idx -= 1;
            }

            if parts[idx] != StatePart::ATerm {
                return false;
            }

            if let Some(matched) = sb8_lookahead(next_cat) {
                return matched;
            }

            if pos < self.sb8_cache_end {
                return self.sb8_cache_result;
            }

            use crate::tables::sentence as se;

            // `next_cat` (the char at `pos`) is already known to be skipped by
            // SB8, so scan forward starting from `self.pos` (the next char).
            let mut result = false;
            let mut cache_end = self.string.len();
            for (rel_idx, c) in self.string[self.pos..].char_indices() {
                if let Some(matched) = sb8_lookahead(se::sentence_category(c).2) {
                    result = matched;
                    cache_end = self.pos + rel_idx;
                    break;
                }
            }

            self.sb8_cache_end = cache_end;
            self.sb8_cache_result = result;
            result
        }
    }

    // https://unicode.org/reports/tr29/#SB8a
    fn match_sb8a(state: &SentenceBreaksState) -> bool {
        // SATerm Close* Sp*
        let &SentenceBreaksState(parts) = state;
        let mut idx = if parts[3] == StatePart::SpPlus { 2 } else { 3 };
        if parts[idx] == StatePart::ClosePlus {
            idx -= 1
        }
        parts[idx] == StatePart::STerm || parts[idx] == StatePart::ATerm
    }

    // https://unicode.org/reports/tr29/#SB9
    fn match_sb9(state: &SentenceBreaksState) -> bool {
        // SATerm Close*
        let &SentenceBreaksState(parts) = state;
        let idx = if parts[3] == StatePart::ClosePlus {
            2
        } else {
            3
        };
        parts[idx] == StatePart::STerm || parts[idx] == StatePart::ATerm
    }

    // https://unicode.org/reports/tr29/#SB11
    fn match_sb11(state: &SentenceBreaksState) -> bool {
        // SATerm Close* Sp* ParaSep?
        let &SentenceBreaksState(parts) = state;
        let mut idx = match parts[3] {
            StatePart::Sep | StatePart::CR | StatePart::LF => 2,
            _ => 3,
        };

        if parts[idx] == StatePart::SpPlus {
            idx -= 1
        }
        if parts[idx] == StatePart::ClosePlus {
            idx -= 1
        }

        parts[idx] == StatePart::STerm || parts[idx] == StatePart::ATerm
    }

    impl<'a> Iterator for SentenceBreaks<'a> {
        // Returns the index of the character which follows a break
        type Item = usize;

        #[inline]
        fn size_hint(&self) -> (usize, Option<usize>) {
            // `next` moves `pos` and never shortens `string`
            let remaining = self.string.len() - self.pos;
            // A sentence could be one character, and the break at the start is
            // only left while `pos` is 0
            let lower = if self.pos == 0 { 2 } else { 1 };
            (cmp::min(remaining, lower), Some(remaining + 1))
        }

        #[inline]
        fn next(&mut self) -> Option<usize> {
            use crate::tables::sentence as se;

            let rest = &self.string[self.pos..];
            for next_char in rest.chars() {
                let position_before = self.pos;
                let state_before = self.state.clone();

                let next_cat = se::sentence_category(next_char).2;

                self.pos += next_char.len_utf8();
                self.state = self.state.next(next_cat);

                match next_cat {
                    // SB1 https://unicode.org/reports/tr29/#SB1
                    _ if state_before.match1(StatePart::Sot) => return Some(position_before),

                    // SB2 is handled when inner iterator (chars) is finished

                    // SB3 https://unicode.org/reports/tr29/#SB3
                    SentenceCat::SC_LF if state_before.match1(StatePart::CR) => continue,

                    // SB4 https://unicode.org/reports/tr29/#SB4
                    _ if state_before.match1(StatePart::Sep)
                        || state_before.match1(StatePart::CR)
                        || state_before.match1(StatePart::LF) =>
                    {
                        return Some(position_before)
                    }

                    // SB5 https://unicode.org/reports/tr29/#SB5
                    SentenceCat::SC_Extend | SentenceCat::SC_Format => self.state = state_before,

                    // SB6 https://unicode.org/reports/tr29/#SB6
                    SentenceCat::SC_Numeric if state_before.match1(StatePart::ATerm) => continue,

                    // SB7 https://unicode.org/reports/tr29/#SB7
                    SentenceCat::SC_Upper
                        if state_before.match2(StatePart::UpperLower, StatePart::ATerm) =>
                    {
                        continue
                    }

                    // SB8 https://unicode.org/reports/tr29/#SB8
                    _ if self.match_sb8(&state_before, position_before, next_cat) => continue,

                    // SB8a https://unicode.org/reports/tr29/#SB8a
                    SentenceCat::SC_SContinue | SentenceCat::SC_STerm | SentenceCat::SC_ATerm
                        if match_sb8a(&state_before) =>
                    {
                        continue
                    }

                    // SB9 https://unicode.org/reports/tr29/#SB9
                    SentenceCat::SC_Close
                    | SentenceCat::SC_Sp
                    | SentenceCat::SC_Sep
                    | SentenceCat::SC_CR
                    | SentenceCat::SC_LF
                        if match_sb9(&state_before) =>
                    {
                        continue
                    }

                    // SB10 https://unicode.org/reports/tr29/#SB10
                    SentenceCat::SC_Sp
                    | SentenceCat::SC_Sep
                    | SentenceCat::SC_CR
                    | SentenceCat::SC_LF
                        if match_sb8a(&state_before) =>
                    {
                        continue
                    }

                    // SB11 https://unicode.org/reports/tr29/#SB11
                    _ if match_sb11(&state_before) => return Some(position_before),

                    // SB998 https://unicode.org/reports/tr29/#SB998
                    _ => continue,
                }
            }

            // SB2 https://unicode.org/reports/tr29/#SB2
            if self.state.match1(StatePart::Sot) || self.state.match1(StatePart::Eot) {
                None
            } else {
                self.state = self.state.end();
                Some(self.pos)
            }
        }
    }

    pub fn new_sentence_breaks(source: &str) -> SentenceBreaks<'_> {
        SentenceBreaks {
            string: source,
            pos: 0,
            state: INITIAL_STATE,
            sb8_cache_end: 0,
            sb8_cache_result: false,
        }
    }
}

/// An iterator over the substrings of a string which, after splitting the string on
/// [sentence boundaries](http://www.unicode.org/reports/tr29/#Sentence_Boundaries),
/// contain any characters with the
/// [Alphabetic](http://unicode.org/reports/tr44/#Alphabetic)
/// property, or with
/// [General_Category=Number](http://unicode.org/reports/tr44/#General_Category_Values).
///
/// This struct is created by the [`unicode_sentences`] method on the [`UnicodeSegmentation`]
/// trait. See its documentation for more.
///
/// [`unicode_sentences`]: trait.UnicodeSegmentation.html#tymethod.unicode_sentences
/// [`UnicodeSegmentation`]: trait.UnicodeSegmentation.html
#[derive(Debug, Clone)]
pub struct UnicodeSentences<'a> {
    inner: Filter<USentenceBounds<'a>, fn(&&str) -> bool>,
}

/// External iterator for a string's
/// [sentence boundaries](http://www.unicode.org/reports/tr29/#Sentence_Boundaries).
///
/// This struct is created by the [`split_sentence_bounds`] method on the [`UnicodeSegmentation`]
/// trait. See its documentation for more.
///
/// [`split_sentence_bounds`]: trait.UnicodeSegmentation.html#tymethod.split_sentence_bounds
/// [`UnicodeSegmentation`]: trait.UnicodeSegmentation.html
#[derive(Debug, Clone)]
pub struct USentenceBounds<'a> {
    iter: fwd::SentenceBreaks<'a>,
    sentence_start: Option<usize>,
}

/// External iterator for sentence boundaries and byte offsets.
///
/// This struct is created by the [`split_sentence_bound_indices`] method on the
/// [`UnicodeSegmentation`] trait. See its documentation for more.
///
/// [`split_sentence_bound_indices`]: trait.UnicodeSegmentation.html#tymethod.split_sentence_bound_indices
/// [`UnicodeSegmentation`]: trait.UnicodeSegmentation.html
#[derive(Debug, Clone)]
pub struct USentenceBoundIndices<'a> {
    start_offset: usize,
    iter: USentenceBounds<'a>,
}

#[inline]
pub fn new_sentence_bounds(source: &str) -> USentenceBounds<'_> {
    USentenceBounds {
        iter: fwd::new_sentence_breaks(source),
        sentence_start: None,
    }
}

#[inline]
pub fn new_sentence_bound_indices(source: &str) -> USentenceBoundIndices<'_> {
    USentenceBoundIndices {
        start_offset: source.as_ptr() as usize,
        iter: new_sentence_bounds(source),
    }
}

#[inline]
pub fn new_unicode_sentences(s: &str) -> UnicodeSentences<'_> {
    use super::UnicodeSegmentation;
    use crate::tables::util::is_alphanumeric;

    fn has_alphanumeric(s: &&str) -> bool {
        s.chars().any(is_alphanumeric)
    }
    let has_alphanumeric: fn(&&str) -> bool = has_alphanumeric; // coerce to fn pointer

    UnicodeSentences {
        inner: s.split_sentence_bounds().filter(has_alphanumeric),
    }
}

impl<'a> Iterator for UnicodeSentences<'a> {
    type Item = &'a str;

    #[inline]
    fn next(&mut self) -> Option<&'a str> {
        self.inner.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<'a> FusedIterator for UnicodeSentences<'a> {}

impl<'a> USentenceBounds<'a> {
    #[inline]
    /// View the underlying data (the part yet to be iterated) as a slice of the original string.
    ///
    /// ```rust
    /// # use unicode_segmentation::UnicodeSegmentation;
    /// let mut iter = "Hello world. Bye now.".split_sentence_bounds();
    /// assert_eq!(iter.as_str(), "Hello world. Bye now.");
    /// assert_eq!(iter.next(), Some("Hello world. "));
    /// assert_eq!(iter.as_str(), "Bye now.");
    /// assert_eq!(iter.next(), Some("Bye now."));
    /// assert_eq!(iter.as_str(), "");
    /// assert_eq!(iter.next(), None);
    /// assert_eq!(iter.as_str(), "");
    /// ```
    pub fn as_str(&self) -> &'a str {
        &self.iter.string[self.sentence_start.unwrap_or(0)..]
    }
}

impl<'a> USentenceBoundIndices<'a> {
    #[inline]
    /// View the underlying data (the part yet to be iterated) as a slice of the original string.
    ///
    /// ```rust
    /// # use unicode_segmentation::UnicodeSegmentation;
    /// let mut iter = "Hello world. Bye now.".split_sentence_bound_indices();
    /// assert_eq!(iter.as_str(), "Hello world. Bye now.");
    /// assert_eq!(iter.next(), Some((0, "Hello world. ")));
    /// assert_eq!(iter.as_str(), "Bye now.");
    /// ```
    pub fn as_str(&self) -> &'a str {
        self.iter.as_str()
    }
}

impl<'a> Iterator for USentenceBounds<'a> {
    type Item = &'a str;

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        // The inner iterator yields break positions, and a sentence spans two of
        // them, so each bound is one less until `next` has taken the first one -
        // saturating, because the inner lower bound is 0 for an empty string and
        // `usize` subtraction would underflow.
        let (lower, upper) = self.iter.size_hint();
        let start = usize::from(self.sentence_start.is_none());
        (
            lower.saturating_sub(start),
            upper.map(|u| u.saturating_sub(start)),
        )
    }

    #[inline]
    fn next(&mut self) -> Option<&'a str> {
        if self.sentence_start.is_none() {
            let start_pos = self.iter.next()?;
            self.sentence_start = Some(start_pos);
        }

        if let Some(break_pos) = self.iter.next() {
            let start_pos = self.sentence_start.unwrap();
            let sentence = &self.iter.string[start_pos..break_pos];
            self.sentence_start = Some(break_pos);
            Some(sentence)
        } else {
            None
        }
    }
}

impl<'a> FusedIterator for USentenceBounds<'a> {}

impl<'a> Iterator for USentenceBoundIndices<'a> {
    type Item = (usize, &'a str);

    #[inline]
    fn next(&mut self) -> Option<(usize, &'a str)> {
        self.iter
            .next()
            .map(|s| (s.as_ptr() as usize - self.start_offset, s))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<'a> FusedIterator for USentenceBoundIndices<'a> {}

#[cfg(test)]
mod tests {
    use super::fwd;
    use crate::tables::sentence::{self as se, SentenceCat};
    use proptest::prelude::*;
    use std::vec::Vec;

    const TEST_ALPHABET: &[char] = &[
        '.',        // SC_ATerm
        '!',        // SC_STerm
        ')',        // SC_Close
        '\u{201d}', // SC_Close (multibyte)
        ' ',        // SC_Sp
        '\u{3000}', // SC_Sp (multibyte)
        'a',        // SC_Lower
        '\u{00e9}', // SC_Lower (multibyte)
        'A',        // SC_Upper
        '\u{4e00}', // SC_OLetter (multibyte)
        '1',        // SC_Numeric
        ',',        // SC_SContinue
        '\u{0085}', // SC_Sep (multibyte)
        '\r',       // SC_CR
        '\n',       // SC_LF
        '\u{0300}', // SC_Extend (multibyte)
        '\u{00ad}', // SC_Format (multibyte)
        '@',        // SC_Any
    ];

    #[test]
    fn test_alphabet_covers_all_sentence_categories() {
        let cats: Vec<SentenceCat> = TEST_ALPHABET
            .iter()
            .map(|&c| se::sentence_category(c).2)
            .collect();
        for expected in [
            se::SC_ATerm,
            se::SC_Any,
            se::SC_CR,
            se::SC_Close,
            se::SC_Extend,
            se::SC_Format,
            se::SC_LF,
            se::SC_Lower,
            se::SC_Numeric,
            se::SC_OLetter,
            se::SC_SContinue,
            se::SC_STerm,
            se::SC_Sep,
            se::SC_Sp,
            se::SC_Upper,
        ] {
            assert!(
                cats.contains(&expected),
                "missing category {:?} in TEST_ALPHABET",
                expected
            );
        }
    }

    // Uncached reference implementation of UAX #29 sentence break positions.
    fn reference_sentence_breaks(source: &str) -> Vec<usize> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum RefPart {
            Sot,
            Other,
            CR,
            LF,
            Sep,
            ATerm,
            UpperLower,
            ClosePlus,
            SpPlus,
            STerm,
        }

        fn advance(parts: [RefPart; 4], cat: SentenceCat) -> [RefPart; 4] {
            match (parts[3], cat) {
                (RefPart::ClosePlus, SentenceCat::SC_Close) => parts,
                (RefPart::SpPlus, SentenceCat::SC_Sp) => parts,
                _ => [
                    parts[1],
                    parts[2],
                    parts[3],
                    match cat {
                        SentenceCat::SC_CR => RefPart::CR,
                        SentenceCat::SC_LF => RefPart::LF,
                        SentenceCat::SC_Sep => RefPart::Sep,
                        SentenceCat::SC_ATerm => RefPart::ATerm,
                        SentenceCat::SC_Upper | SentenceCat::SC_Lower => RefPart::UpperLower,
                        SentenceCat::SC_Close => RefPart::ClosePlus,
                        SentenceCat::SC_Sp => RefPart::SpPlus,
                        SentenceCat::SC_STerm => RefPart::STerm,
                        _ => RefPart::Other,
                    },
                ],
            }
        }

        fn ref_sb8(parts: [RefPart; 4], ahead: &str) -> bool {
            let mut idx = if parts[3] == RefPart::SpPlus { 2 } else { 3 };
            if parts[idx] == RefPart::ClosePlus {
                idx -= 1;
            }
            if parts[idx] == RefPart::ATerm {
                for next_char in ahead.chars() {
                    match se::sentence_category(next_char).2 {
                        se::SC_Lower => return true,
                        se::SC_OLetter
                        | se::SC_Upper
                        | se::SC_Sep
                        | se::SC_CR
                        | se::SC_LF
                        | se::SC_STerm
                        | se::SC_ATerm => return false,
                        _ => continue,
                    }
                }
            }
            false
        }

        fn ref_sb8a(parts: [RefPart; 4]) -> bool {
            let mut idx = if parts[3] == RefPart::SpPlus { 2 } else { 3 };
            if parts[idx] == RefPart::ClosePlus {
                idx -= 1;
            }
            parts[idx] == RefPart::STerm || parts[idx] == RefPart::ATerm
        }

        fn ref_sb9(parts: [RefPart; 4]) -> bool {
            let idx = if parts[3] == RefPart::ClosePlus { 2 } else { 3 };
            parts[idx] == RefPart::STerm || parts[idx] == RefPart::ATerm
        }

        fn ref_sb11(parts: [RefPart; 4]) -> bool {
            let mut idx = match parts[3] {
                RefPart::Sep | RefPart::CR | RefPart::LF => 2,
                _ => 3,
            };
            if parts[idx] == RefPart::SpPlus {
                idx -= 1;
            }
            if parts[idx] == RefPart::ClosePlus {
                idx -= 1;
            }
            parts[idx] == RefPart::STerm || parts[idx] == RefPart::ATerm
        }

        let mut breaks = Vec::new();
        let mut pos = 0;
        let mut state = [RefPart::Sot; 4];

        while pos < source.len() {
            let rest = &source[pos..];
            let next_char = rest.chars().next().unwrap();
            let position_before = pos;
            let state_before = state;
            let next_cat = se::sentence_category(next_char).2;

            pos += next_char.len_utf8();
            state = advance(state, next_cat);

            let is_break = match next_cat {
                _ if state_before[3] == RefPart::Sot => true,
                SentenceCat::SC_LF if state_before[3] == RefPart::CR => false,
                _ if matches!(state_before[3], RefPart::Sep | RefPart::CR | RefPart::LF) => true,
                SentenceCat::SC_Extend | SentenceCat::SC_Format => {
                    state = state_before;
                    false
                }
                SentenceCat::SC_Numeric if state_before[3] == RefPart::ATerm => false,
                SentenceCat::SC_Upper
                    if state_before[2] == RefPart::UpperLower
                        && state_before[3] == RefPart::ATerm =>
                {
                    false
                }
                _ if ref_sb8(state_before, rest) => false,
                SentenceCat::SC_SContinue | SentenceCat::SC_STerm | SentenceCat::SC_ATerm
                    if ref_sb8a(state_before) =>
                {
                    false
                }
                SentenceCat::SC_Close
                | SentenceCat::SC_Sp
                | SentenceCat::SC_Sep
                | SentenceCat::SC_CR
                | SentenceCat::SC_LF
                    if ref_sb9(state_before) =>
                {
                    false
                }
                SentenceCat::SC_Sp
                | SentenceCat::SC_Sep
                | SentenceCat::SC_CR
                | SentenceCat::SC_LF
                    if ref_sb8a(state_before) =>
                {
                    false
                }
                _ if ref_sb11(state_before) => true,
                _ => false,
            };

            if is_break {
                breaks.push(position_before);
            }
        }

        if state[3] != RefPart::Sot {
            breaks.push(pos);
        }

        breaks
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(10000))]

        #[test]
        fn proptest_cached_sentence_breaks_matches_reference(
            chars in proptest::collection::vec(proptest::sample::select(TEST_ALPHABET), 0..64)
        ) {
            let s: std::string::String = chars.into_iter().collect();
            let actual: Vec<usize> = fwd::new_sentence_breaks(&s).collect();
            let expected = reference_sentence_breaks(&s);
            prop_assert_eq!(&actual, &expected);

            // Cloning mid-iteration must preserve the cache and yield the same suffix.
            let mut iter = fwd::new_sentence_breaks(&s);
            let mut prefix = Vec::new();
            if let Some(first) = iter.next() {
                prefix.push(first);
                let cloned = iter.clone();
                let suffix: Vec<usize> = cloned.collect();
                let mut combined = prefix;
                combined.extend(suffix);
                prop_assert_eq!(combined, expected);
            }
        }
    }

    #[test]
    fn test_sentence_bounds_as_str() {
        use crate::UnicodeSegmentation;

        for s in ["", "One.", "Hello world. Bye now. See you!"] {
            let mut iter = s.split_sentence_bounds();
            let mut rest = s;
            assert_eq!(iter.as_str(), rest);
            while let Some(sentence) = iter.next() {
                assert!(rest.starts_with(sentence));
                rest = &rest[sentence.len()..];
                assert_eq!(iter.as_str(), rest);
            }
            assert_eq!(iter.as_str(), "");

            let mut iter = s.split_sentence_bound_indices();
            let mut rest = s;
            assert_eq!(iter.as_str(), rest);
            while let Some((_, sentence)) = iter.next() {
                assert!(rest.starts_with(sentence));
                rest = &rest[sentence.len()..];
                assert_eq!(iter.as_str(), rest);
            }
            assert_eq!(iter.as_str(), "");
        }
    }
}
