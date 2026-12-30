//! 照合のための文字の揃え方（doc/SPECIFICATION.md 第 5.2 節）。
//!
//! Unicode の正規化を全て行う表は大きいので、日本語の入力で実際に揺れる
//! 全角の英数字と記号、半角カタカナだけを扱う。

/// U+FF61 から U+FF9D までの半角の字に対応する全角の字
const FULL_KANA: &str =
    "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";

/// 全角と半角の違い、大文字と小文字の違いをなくす
pub fn fold(text: &str) -> String {
    fold_width(text).to_lowercase()
}

/// 全角の英数字と記号を半角に、半角のカタカナを全角に揃える
pub fn fold_width(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{FF61}'..='\u{FF9D}' => {
                let full = FULL_KANA.chars().nth(c as usize - 0xFF61).unwrap_or(c);
                // 半角では濁点と半濁点が独立した 1 字になっている
                match chars.peek().and_then(|&mark| with_mark(full, mark)) {
                    Some(joined) => {
                        chars.next();
                        joined
                    }
                    None => full,
                }
            }
            '\u{FF9E}' => '゛',
            '\u{FF9F}' => '゜',
            _ => c,
        });
    }
    out
}

/// カタカナに半角の濁点か半濁点を合わせた 1 字。合わせられなければ `None`。
fn with_mark(kana: char, mark: char) -> Option<char> {
    let next = |n: u32| char::from_u32(kana as u32 + n);
    match (mark, kana) {
        ('\u{FF9E}', 'ウ') => Some('ヴ'),
        ('\u{FF9E}', _) if "カキクケコサシスセソタチツテトハヒフヘホ".contains(kana) => {
            next(1)
        }
        ('\u{FF9F}', _) if "ハヒフヘホ".contains(kana) => next(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_width_letters_digits_and_symbols_become_half_width() {
        assert_eq!(
            fold_width("Ｒｅｐｏｒｔ　２０２６：＃！～"),
            "Report 2026:#!~"
        );
    }

    #[test]
    fn every_half_width_kana_maps_to_its_full_width_form() {
        assert_eq!(FULL_KANA.chars().count(), 0xFF9D - 0xFF61 + 1);
        assert_eq!(
            fold_width("ｱｲｳｴｵｯｬｭｮﾜｦﾝｰ｡｢｣､･"),
            "アイウエオッャュョワヲンー。「」、・"
        );
    }

    #[test]
    fn half_width_voiced_marks_join_the_preceding_kana() {
        assert_eq!(fold_width("ｶﾞｷﾞｸﾞｹﾞｺﾞｻﾞｼﾞｽﾞｾﾞｿﾞ"), "ガギグゲゴザジズゼゾ");
        assert_eq!(fold_width("ﾀﾞﾁﾞﾂﾞﾃﾞﾄﾞﾊﾞﾋﾞﾌﾞﾍﾞﾎﾞ"), "ダヂヅデドバビブベボ");
        assert_eq!(fold_width("ﾊﾟﾋﾟﾌﾟﾍﾟﾎﾟｳﾞ"), "パピプペポヴ");
        assert_eq!(fold_width("ｱﾞﾟ"), "ア゛゜", "合わせられない印は残す");
    }

    #[test]
    fn other_text_is_left_alone() {
        assert_eq!(
            fold_width("月次レポート ガ C:\\a_b%.txt"),
            "月次レポート ガ C:\\a_b%.txt"
        );
        assert_eq!(fold("ＡbC"), "abc");
    }
}
