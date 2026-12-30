//! Numeric-to-tone-mark pinyin conversion using `pinyin_pro`.

use pinyin_pro::convert::convert_array;
use pinyin_pro::options::{ConvertFormat, ConvertOptions};

/// Converts space-separated numeric pinyin (`ni3 hao3`) to tone marks
/// (`nǐ hǎo`).
///
/// Tokens are split on a literal ASCII space and rejoined with one.
/// Neutral-tone tokens (`ma5`) remain unchanged.
#[must_use]
pub fn convert_num_to_symbol(input: &str) -> String {
    let options = ConvertOptions {
        format: ConvertFormat::NumToSymbol,
        ..ConvertOptions::default()
    };
    let tokens = input.split(' ').map(str::to_owned).collect();
    convert_array(tokens, options).join(" ")
}

#[cfg(test)]
mod tests {
    use super::convert_num_to_symbol;

    #[test]
    fn converts_cedict_pinyin_to_tone_marks() {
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
    fn converts_uppercase_and_unknown_tokens() {
        assert_eq!(convert_num_to_symbol("Ni3"), "Nǐ");
        assert_eq!(convert_num_to_symbol("ni6"), "ni6");
        assert_eq!(convert_num_to_symbol("ma0"), "ma");
        assert_eq!(convert_num_to_symbol("lv0"), "lü");
    }
}
