// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Named characters and other special characters (RFC 0002, "Named
//! characters and `Method` names").

/// The `\[Name]` characters RT-Math reads, sorted by name (byte order) for
/// binary search. Code points are Mathematica's, checked with Mathematica
/// 2026-12-09. Note `\[Epsilon]` is `ϵ` and `\[Phi]` is `ϕ`; the more common
/// glyphs `ε` and `φ` are `\[CurlyEpsilon]` and `\[CurlyPhi]`. `\[Rule]`,
/// `\[RuleDelayed]`, `\[ImaginaryI]` and `\[ExponentialE]` are in Unicode's
/// private use area, as in Mathematica.
const NAMED: [(&str, char); 72] = [
    ("Alpha", '\u{03B1}'),
    ("Beta", '\u{03B2}'),
    ("CapitalAlpha", '\u{0391}'),
    ("CapitalBeta", '\u{0392}'),
    ("CapitalChi", '\u{03A7}'),
    ("CapitalDelta", '\u{0394}'),
    ("CapitalDigamma", '\u{03DC}'),
    ("CapitalEpsilon", '\u{0395}'),
    ("CapitalEta", '\u{0397}'),
    ("CapitalGamma", '\u{0393}'),
    ("CapitalIota", '\u{0399}'),
    ("CapitalKappa", '\u{039A}'),
    ("CapitalKoppa", '\u{03DE}'),
    ("CapitalLambda", '\u{039B}'),
    ("CapitalMu", '\u{039C}'),
    ("CapitalNu", '\u{039D}'),
    ("CapitalOmega", '\u{03A9}'),
    ("CapitalOmicron", '\u{039F}'),
    ("CapitalPhi", '\u{03A6}'),
    ("CapitalPi", '\u{03A0}'),
    ("CapitalPsi", '\u{03A8}'),
    ("CapitalRho", '\u{03A1}'),
    ("CapitalSampi", '\u{03E0}'),
    ("CapitalSigma", '\u{03A3}'),
    ("CapitalStigma", '\u{03DA}'),
    ("CapitalTau", '\u{03A4}'),
    ("CapitalTheta", '\u{0398}'),
    ("CapitalUpsilon", '\u{03A5}'),
    ("CapitalXi", '\u{039E}'),
    ("CapitalZeta", '\u{0396}'),
    ("Chi", '\u{03C7}'),
    ("CurlyCapitalUpsilon", '\u{03D2}'),
    ("CurlyEpsilon", '\u{03B5}'),
    ("CurlyKappa", '\u{03F0}'),
    ("CurlyPhi", '\u{03C6}'),
    ("CurlyPi", '\u{03D6}'),
    ("CurlyRho", '\u{03F1}'),
    ("CurlyTheta", '\u{03D1}'),
    ("Degree", '\u{00B0}'),
    ("Delta", '\u{03B4}'),
    ("Digamma", '\u{03DD}'),
    ("Element", '\u{2208}'),
    ("Epsilon", '\u{03F5}'),
    ("Eta", '\u{03B7}'),
    ("ExponentialE", '\u{F74D}'),
    ("FinalSigma", '\u{03C2}'),
    ("Gamma", '\u{03B3}'),
    ("ImaginaryI", '\u{F74E}'),
    ("Infinity", '\u{221E}'),
    ("Iota", '\u{03B9}'),
    ("Kappa", '\u{03BA}'),
    ("Koppa", '\u{03DF}'),
    ("Lambda", '\u{03BB}'),
    ("Mu", '\u{03BC}'),
    ("Nu", '\u{03BD}'),
    ("Omega", '\u{03C9}'),
    ("Omicron", '\u{03BF}'),
    ("PartialD", '\u{2202}'),
    ("Phi", '\u{03D5}'),
    ("Pi", '\u{03C0}'),
    ("Psi", '\u{03C8}'),
    ("Rho", '\u{03C1}'),
    ("Rule", '\u{F522}'),
    ("RuleDelayed", '\u{F51F}'),
    ("Sampi", '\u{03E1}'),
    ("Sigma", '\u{03C3}'),
    ("Stigma", '\u{03DB}'),
    ("Tau", '\u{03C4}'),
    ("Theta", '\u{03B8}'),
    ("Upsilon", '\u{03C5}'),
    ("Xi", '\u{03BE}'),
    ("Zeta", '\u{03B6}'),
];

/// The character `\[name]` stands for, if RT-Math knows it.
pub(crate) fn named(name: &str) -> Option<char> {
    NAMED
        .binary_search_by(|(n, _)| n.as_bytes().cmp(name.as_bytes()))
        .ok()
        .map(|i| NAMED[i].1)
}

/// `\[Rule]`, as Mathematica stores it.
pub(crate) const RULE: char = '\u{F522}';
/// `\[RuleDelayed]`, as Mathematica stores it.
pub(crate) const RULE_DELAYED: char = '\u{F51F}';
/// `\[Element]`.
pub(crate) const ELEMENT: char = '\u{2208}';
/// `\[PartialD]`.
pub(crate) const PARTIAL_D: char = '\u{2202}';
/// `→`, read as `\[Rule]` (in Mathematica it is `\[RightArrow]`).
pub(crate) const RIGHT_ARROW: char = '\u{2192}';
/// `⧴`, read as `\[RuleDelayed]`.
pub(crate) const RULE_DELAYED_SIGN: char = '\u{29F4}';

/// The symbol a character means on its own, for characters that are not
/// letters and so never join a name: `∞` and `°`, and Mathematica's
/// private-use forms of `\[ImaginaryI]` and `\[ExponentialE]`.
pub(crate) fn standalone_symbol(c: char) -> Option<&'static str> {
    match c {
        '\u{221E}' => Some("System`Infinity"),
        '\u{B0}' => Some("System`Degree"),
        '\u{F74E}' => Some("System`I"),
        '\u{F74D}' => Some("System`E"),
        _ => None,
    }
}

/// The symbol a letter-like name means when it is the whole name: `π` is
/// `Pi`, and the standard Unicode forms `ⅈ` and `ⅇ` are `I` and `E` (RFC
/// 0002). Inside a longer name they are ordinary letters (`aπ` is a symbol
/// of its own), as in Mathematica.
pub(crate) fn letter_like_symbol(name: &str) -> Option<&'static str> {
    match name {
        "\u{3C0}" => Some("System`Pi"),
        "\u{2148}" => Some("System`I"),
        "\u{2147}" => Some("System`E"),
        _ => None,
    }
}

/// The character a box escape such as `\(` stands for inside a string:
/// Mathematica's private-use box characters, so strings written by
/// Mathematica read back unchanged. Outside strings box syntax is an error.
pub(crate) fn box_escape(c: u8) -> Option<char> {
    Some(match c {
        b'!' => '\u{F7C1}',
        b'(' => '\u{F7C9}',
        b')' => '\u{F7C0}',
        b'*' => '\u{F7C8}',
        b'@' => '\u{F7C2}',
        b'^' => '\u{F7C6}',
        b'_' => '\u{F7CA}',
        b'%' => '\u{F7C5}',
        b'&' => '\u{F7C7}',
        b'+' => '\u{F7CB}',
        b'/' => '\u{F7CC}',
        b'`' => '\u{F7CD}',
        _ => return None,
    })
}

/// The name of a character in the list, for printing characters that have
/// no visible form of their own, such as `\[Rule]`.
pub(crate) fn name_of(c: char) -> Option<&'static str> {
    NAMED.iter().find(|entry| entry.1 == c).map(|entry| entry.0)
}

/// The escape letter of a box character: `(` for `\(`. The inverse of
/// [`box_escape`].
pub(crate) fn box_escape_letter(c: char) -> Option<u8> {
    b"!()*@^_%&+/`"
        .iter()
        .copied()
        .find(|&b| box_escape(b) == Some(c))
}

/// Whether `c` is in one of Unicode's private use areas.
pub(crate) fn is_private_use(c: char) -> bool {
    matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        assert!(
            NAMED
                .windows(2)
                .all(|w| w[0].0.as_bytes() < w[1].0.as_bytes())
        );
        let mut chars: Vec<char> = NAMED.iter().map(|e| e.1).collect();
        chars.sort_unstable();
        chars.dedup();
        assert_eq!(chars.len(), NAMED.len());
    }

    #[test]
    fn lookup() {
        assert_eq!(named("Alpha"), Some('α'));
        assert_eq!(named("CapitalOmega"), Some('Ω'));
        assert_eq!(named("CurlyPhi"), Some('φ'));
        assert_eq!(named("Phi"), Some('ϕ'));
        assert_eq!(named("Infinity"), Some('∞'));
        assert_eq!(named("Rule"), Some(RULE));
        assert_eq!(named("alpha"), None);
        assert_eq!(named("Bullet"), None);
        assert_eq!(named(""), None);
    }

    #[test]
    fn reverse_lookups() {
        assert_eq!(name_of(RULE), Some("Rule"));
        assert_eq!(name_of('\u{F74E}'), Some("ImaginaryI"));
        assert_eq!(name_of('x'), None);
        for b in *b"!()*@^_%&+/`" {
            let c = box_escape(b).unwrap();
            assert!(is_private_use(c));
            assert_eq!(box_escape_letter(c), Some(b));
        }
        assert_eq!(box_escape_letter('('), None);
        assert!(is_private_use(RULE) && !is_private_use('α'));
    }

    #[test]
    fn greek_letters_are_letters() {
        // The lexer and rtm-core's symbol table both take letters from
        // char::is_alphabetic, so every Greek entry can be part of a name.
        for (name, c) in NAMED {
            let greek = ('\u{370}'..='\u{3FF}').contains(&c);
            assert_eq!(greek, c.is_alphabetic(), "{name}");
        }
        assert!('\u{2148}'.is_alphabetic() && '\u{2147}'.is_alphabetic());
        assert!(!'\u{F74E}'.is_alphanumeric() && !'∞'.is_alphanumeric() && !'°'.is_alphanumeric());
    }
}
