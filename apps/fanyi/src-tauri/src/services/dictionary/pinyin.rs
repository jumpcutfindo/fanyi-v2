//! Numeric-to-tone-mark pinyin conversion matching `pinyin-pro` 3.27.0
//! `convert(value, { format: 'numToSymbol' })`.

/// Tone-mark replacements keyed by the first matching substring, in the same
/// insertion order as `pinyin-pro`'s `toneMap`. The order is observable for
/// tokens containing more than one possible vowel key (for example `lve4`
/// converts to `lvè` because `e` is checked before `v`).
const TONE_KEYS: [(&str, [&str; 5]); 12] = [
    ("a", ["a", "ā", "á", "ǎ", "à"]),
    ("o", ["o", "ō", "ó", "ǒ", "ò"]),
    ("e", ["e", "ē", "é", "ě", "è"]),
    ("ü", ["ü", "ǖ", "ǘ", "ǚ", "ǜ"]),
    ("v", ["ü", "ǖ", "ǘ", "ǚ", "ǜ"]),
    ("ui", ["ui", "uī", "uí", "uǐ", "uì"]),
    ("iu", ["iu", "iū", "iú", "iǔ", "iù"]),
    ("i", ["i", "ī", "í", "ǐ", "ì"]),
    ("u", ["u", "ū", "ú", "ǔ", "ù"]),
    ("n", ["n", "n\u{0304}", "ń", "ň", "ǹ"]),
    ("m", ["m", "m\u{0304}", "ḿ", "m\u{030c}", "m\u{0300}"]),
    ("ê", ["ê", "ê\u{0304}", "ế", "ê\u{030c}", "ề"]),
];

/// Converts space-separated numeric pinyin (`ni3 hao3`) to tone marks
/// (`nǐ hǎo`) using the same per-token rules as `pinyin-pro`.
///
/// Tokens are split on a literal ASCII space, the trailing tone digit must be
/// `0` through `4`, and the first matching key in [`TONE_KEYS`] receives the
/// tone mark. Tokens without a convertible key are returned unchanged (for
/// example neutral-tone `ma5`).
#[must_use]
pub fn convert_num_to_symbol(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for (index, token) in input.split(' ').enumerate() {
        if index > 0 {
            output.push(' ');
        }
        output.push_str(&convert_token(token));
    }
    output
}

fn convert_token(token: &str) -> String {
    let Some(last) = token.chars().last() else {
        return String::new();
    };
    let Some(tone) = last.to_digit(10).filter(|tone| *tone <= 4) else {
        return token.to_string();
    };

    let stem = &token[..token.len() - last.len_utf8()];
    for (key, forms) in TONE_KEYS {
        if let Some(position) = stem.find(key) {
            let mut converted = String::with_capacity(stem.len() + 2);
            converted.push_str(&stem[..position]);
            converted.push_str(forms[tone as usize]);
            converted.push_str(&stem[position + key.len()..]);
            return converted;
        }
    }

    token.to_string()
}

#[cfg(test)]
mod tests {
    use super::convert_num_to_symbol;

    #[test]
    fn when_converting_cedict_pinyin_then_tone_marks_match_pinyin_pro() {
        let cases = [
            ("ni3 hao3", "nǐ hǎo"),
            ("zhong1 guo2", "zhōng guó"),
            ("lv4 se4", "lǜ sè"),
            ("lu:4", "lù:"),
            ("nu:3 er2", "nǔ: ér"),
            ("nv3", "nǚ"),
            ("lve4", "lvè"),
            ("lue4", "luè"),
            ("lüe4", "lüè"),
            ("ma5", "ma5"),
            ("de5", "de5"),
            ("you3 yi4 si1", "yǒu yì sī"),
            ("liu2 shui3", "liú shuǐ"),
            ("gui4 zhou1", "guì zhōu"),
            ("dui4", "duì"),
            ("xiong2 mao1", "xióng māo"),
            ("yuan2", "yuán"),
            ("r5", "r5"),
            ("hm5", "hm5"),
            ("n2", "ń"),
            ("ng2", "ńg"),
            ("m2", "ḿ"),
            ("ê1", "ê̄"),
            ("a1 a2 a3 a4 a5", "ā á ǎ à a5"),
            ("o1 o2 o3 o4 o5", "ō ó ǒ ò o5"),
            ("e1 e2 e3 e4 e5", "ē é ě è e5"),
            ("ni3hao3", "ni3hǎo"),
            ("xi1an1", "xi1ān"),
            ("", ""),
            ("ni3  hao3", "nǐ  hǎo"),
        ];

        for (input, expected) in cases {
            assert_eq!(convert_num_to_symbol(input), expected, "input {input:?}");
        }
    }

    #[test]
    fn when_converting_uppercase_or_unknown_tokens_then_behavior_matches_existing_lowercase_call() {
        // The Electron parser lowercases before calling pinyin-pro, so callers
        // in this module do the same. This test pins the standalone contract.
        assert_eq!(convert_num_to_symbol("Ni3"), "Nǐ");
        assert_eq!(convert_num_to_symbol("ni6"), "ni6");
        assert_eq!(convert_num_to_symbol("ma0"), "ma");
        assert_eq!(convert_num_to_symbol("lv0"), "lü");
    }
}
