use unicode_normalization::UnicodeNormalization;

/// Kết quả chuyển mã bảng mã tiếng Việt cũ (TCVN3 / VNI) sang Unicode chuẩn (FR-4-N-09).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionOutcome {
    pub text: String,
    pub confident: bool,
}

/// Chuyển chuỗi TCVN3 (ABC, font `.VnTime`, `.VnArial`...) sang Unicode NFC.
///
/// Hỗ trợ cả code point Windows-1252 (0x80..0x9F như `¸` U+00B8, `Õ` U+00D5, `í` U+00ED...)
/// đúng theo cách Microsoft Word lưu văn bản `.Vn*` trong XML UTF-8.
pub fn convert_tcvn3_to_unicode(input: &str) -> ConversionOutcome {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        if let Some(mapped) = map_tcvn3_char(ch) {
            out.push(mapped);
        } else {
            out.push(ch);
        }
    }
    let normalized: String = out.nfc().collect();
    let confident = is_plausible_vietnamese_or_english(&normalized);
    ConversionOutcome {
        text: normalized,
        confident,
    }
}

fn map_tcvn3_char(ch: char) -> Option<char> {
    // Bảng ánh xạ chuẩn TCVN3 (ABC) -> Unicode theo bảng mã Windows-1252 mà Word ghi ra XML
    match ch {
        '\u{00A1}' => Some('Ă'),
        '\u{00A2}' => Some('Â'),
        '\u{00A3}' => Some('Ê'),
        '\u{00A4}' => Some('Ô'),
        '\u{00A5}' => Some('Ơ'),
        '\u{00A6}' => Some('Ư'),
        '\u{00A7}' => Some('Đ'),
        '\u{00A8}' => Some('ă'),
        '\u{00A9}' => Some('â'),
        '\u{00AA}' => Some('ê'),
        '\u{00AB}' => Some('ô'),
        '\u{00AC}' => Some('ơ'),
        '\u{00AD}' => Some('ư'),
        '\u{00AE}' => Some('đ'),

        '\u{00B5}' => Some('à'),
        '\u{00B6}' => Some('ả'),
        '\u{00B7}' => Some('ã'),
        '\u{00B8}' => Some('á'),
        '\u{00B9}' => Some('ạ'),

        '\u{00BB}' => Some('ằ'),
        '\u{00BC}' => Some('ẳ'),
        '\u{00BD}' => Some('ẵ'),
        '\u{00BE}' => Some('ắ'),
        '\u{00C6}' => Some('ặ'),

        '\u{00C7}' => Some('ầ'),
        '\u{00C8}' => Some('ẩ'),
        '\u{00C9}' => Some('ẫ'),
        '\u{00CA}' => Some('ấ'),
        '\u{00CB}' => Some('ậ'),

        '\u{00CC}' => Some('è'),
        '\u{00CE}' => Some('ẻ'),
        '\u{00CF}' => Some('ẽ'),
        '\u{00D0}' => Some('é'),
        '\u{00D1}' => Some('ẹ'),

        '\u{00D2}' => Some('ề'),
        '\u{00D3}' => Some('ể'),
        '\u{00D4}' => Some('ễ'),
        '\u{00D5}' => Some('ế'),
        '\u{00D6}' => Some('ệ'),

        '\u{00D7}' => Some('ì'),
        '\u{00D8}' => Some('ỉ'),
        '\u{00DC}' => Some('ĩ'),
        '\u{00DD}' => Some('í'),
        '\u{00DE}' => Some('ị'),

        '\u{00DF}' => Some('ò'),
        '\u{00E1}' => Some('ỏ'),
        '\u{00E2}' => Some('õ'),
        '\u{00E3}' => Some('ó'),
        '\u{00E4}' => Some('ọ'),

        '\u{00E5}' => Some('ồ'),
        '\u{00E6}' => Some('ổ'),
        '\u{00E7}' => Some('ỗ'),
        '\u{00E8}' => Some('ố'),
        '\u{00E9}' => Some('ộ'),

        '\u{00EA}' => Some('ờ'),
        '\u{00EB}' => Some('ở'),
        '\u{00EC}' => Some('ỡ'),
        '\u{00ED}' => Some('ớ'),
        '\u{00EE}' => Some('ợ'),

        '\u{00EF}' => Some('ù'),
        '\u{00F1}' => Some('ủ'),
        '\u{00F2}' => Some('ũ'),
        '\u{00F3}' => Some('ú'),
        '\u{00F4}' => Some('ụ'),

        '\u{00F5}' => Some('ừ'),
        '\u{00F6}' => Some('ử'),
        '\u{00F7}' => Some('ữ'),
        '\u{00F8}' => Some('ứ'),
        '\u{00F9}' => Some('ự'),

        '\u{00FA}' => Some('ỳ'),
        '\u{00FB}' => Some('ỷ'),
        '\u{00FC}' => Some('ỹ'),
        '\u{00FD}' => Some('ý'),
        '\u{00FE}' => Some('ỵ'),
        _ => None,
    }
}

/// Chuyển chuỗi VNI-Windows (font `VNI-Times`, `VNI-Helve`...) sang Unicode NFC.
pub fn convert_vni_to_unicode(input: &str) -> ConversionOutcome {
    // Bảng quy đổi cặp 2 ký tự VNI -> Unicode trước, sau đó ký tự đơn VNI -> Unicode
    const VNI_PAIRS: &[(&str, char)] = &[
        // a + dấu
        ("aù", 'á'),
        ("aø", 'à'),
        ("aû", 'ả'),
        ("aõ", 'ã'),
        ("aï", 'ạ'),
        ("aâ", 'â'),
        ("aá", 'ấ'),
        ("aà", 'ầ'),
        ("aå", 'ẩ'),
        ("aã", 'ẫ'),
        ("aä", 'ậ'),
        ("aê", 'ă'),
        ("aé", 'ắ'),
        ("aè", 'ằ'),
        ("aú", 'ẳ'),
        ("aü", 'ẵ'),
        ("aë", 'ặ'),
        ("AÙ", 'Á'),
        ("AØ", 'À'),
        ("AÛ", 'Ả'),
        ("AÕ", 'Ã'),
        ("AÏ", 'Ạ'),
        ("AÂ", 'Â'),
        ("AÁ", 'Ấ'),
        ("AÀ", 'Ầ'),
        ("AÅ", 'Ẩ'),
        ("AÃ", 'Ẫ'),
        ("AÄ", 'Ậ'),
        ("AÊ", 'Ă'),
        ("AÉ", 'Ắ'),
        ("AÈ", 'Ằ'),
        ("AÚ", 'Ẳ'),
        ("AÜ", 'Ẵ'),
        ("AË", 'Ặ'),
        // e + dấu
        ("eù", 'é'),
        ("eø", 'è'),
        ("eû", 'ẻ'),
        ("eõ", 'ẽ'),
        ("eï", 'ẹ'),
        ("eâ", 'ê'),
        ("eá", 'ế'),
        ("eà", 'ề'),
        ("eå", 'ể'),
        ("eã", 'ễ'),
        ("eä", 'ệ'),
        ("EÙ", 'É'),
        ("EØ", 'È'),
        ("EÛ", 'Ẻ'),
        ("EÕ", 'Ẽ'),
        ("EÏ", 'Ẹ'),
        ("EÂ", 'Ê'),
        ("EÁ", 'Ế'),
        ("EÀ", 'Ề'),
        ("EÅ", 'Ể'),
        ("EÃ", 'Ễ'),
        ("EÄ", 'Ệ'),
        // o + dấu
        ("où", 'ó'),
        ("oø", 'ò'),
        ("oû", 'ỏ'),
        ("oõ", 'õ'),
        ("oï", 'ọ'),
        ("oâ", 'ô'),
        ("oá", 'ố'),
        ("oà", 'ồ'),
        ("oå", 'ổ'),
        ("oã", 'ỗ'),
        ("oä", 'ộ'),
        ("OÙ", 'Ó'),
        ("OØ", 'Ò'),
        ("OÛ", 'Ỏ'),
        ("OÕ", 'Õ'),
        ("OÏ", 'Ọ'),
        ("OÂ", 'Ô'),
        ("OÁ", 'Ố'),
        ("OÀ", 'Ồ'),
        ("OÅ", 'Ổ'),
        ("OÃ", 'Ỗ'),
        ("OÄ", 'Ộ'),
        // ơ + dấu
        ("ôù", 'ớ'),
        ("ôø", 'ờ'),
        ("ôû", 'ở'),
        ("ôõ", 'ỡ'),
        ("ôï", 'ợ'),
        ("ÔÙ", 'Ớ'),
        ("ÔØ", 'Ờ'),
        ("ÔÛ", 'Ở'),
        ("ÔÕ", 'Ỡ'),
        ("ÔÏ", 'Ợ'),
        // u + dấu
        ("uù", 'ú'),
        ("uø", 'ù'),
        ("uû", 'ủ'),
        ("uõ", 'ũ'),
        ("uï", 'ụ'),
        ("UÙ", 'Ú'),
        ("UØ", 'Ù'),
        ("UÛ", 'Ủ'),
        ("UÕ", 'Ũ'),
        ("UÏ", 'Ụ'),
        // ư + dấu
        ("öù", 'ứ'),
        ("öø", 'ừ'),
        ("öû", 'ử'),
        ("öõ", 'ữ'),
        ("öï", 'ự'),
        ("ÖÙ", 'Ứ'),
        ("ÖØ", 'Ừ'),
        ("ÖÛ", 'Ử'),
        ("ÖÕ", 'Ữ'),
        ("ÖÏ", 'Ự'),
        // y + dấu
        ("yù", 'ý'),
        ("yø", 'ỳ'),
        ("yû", 'ỷ'),
        ("yõ", 'ỹ'),
        ("yï", 'ỵ'),
        ("YÙ", 'Ý'),
        ("YØ", 'Ỳ'),
        ("YÛ", 'Ỷ'),
        ("YÕ", 'Ỹ'),
        ("YÏ", 'Ỵ'),
    ];

    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 16);
    let mut i = 0;

    while i < chars.len() {
        if i + 1 < chars.len() {
            let mut pair = String::with_capacity(4);
            pair.push(chars[i]);
            pair.push(chars[i + 1]);
            if let Some(&(_, mapped)) = VNI_PAIRS.iter().find(|&&(p, _)| p == pair) {
                out.push(mapped);
                i += 2;
                continue;
            }
        }

        let mapped = match chars[i] {
            'ñ' => 'đ',
            'Ñ' => 'Đ',
            'í' => 'í',
            'ì' => 'ì',
            'æ' => 'ỉ',
            'ó' => 'ĩ',
            'ò' => 'ị',
            'Í' => 'Í',
            'Ì' => 'Ì',
            'Æ' => 'Ỉ',
            'Ó' => 'Ĩ',
            'Ò' => 'Ị',
            'ô' => 'ơ',
            'Ô' => 'Ơ',
            'ö' => 'ư',
            'Ö' => 'Ư',
            other => other,
        };
        out.push(mapped);
        i += 1;
    }

    let normalized: String = out.nfc().collect();
    let confident = is_plausible_vietnamese_or_english(&normalized);
    ConversionOutcome {
        text: normalized,
        confident,
    }
}

/// Kiểm tra tỉ lệ ký tự hợp lệ (tiếng Việt + ASCII + dấu câu) để phát hiện chuyển mã nghi ngờ (EX-17).
fn is_plausible_vietnamese_or_english(text: &str) -> bool {
    let mut total = 0usize;
    let mut weird = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        total += 1;
        let ok = ch.is_ascii()
            || is_vietnamese_char(ch)
            || matches!(
                ch,
                '–' | '—' | '•' | '“' | '”' | '‘' | '’' | '…' | '°' | '×' | '÷'
            );
        if !ok {
            weird += 1;
        }
    }
    if total == 0 {
        return true;
    }
    // Nghi ngờ nếu > 10% ký tự vẫn nằm ngoài tập tiếng Việt/ASCII chuẩn
    weird * 10 <= total
}

fn is_vietnamese_char(c: char) -> bool {
    matches!(
        c,
        'À'..='Ã' | 'È'..='Ê' | 'Ì' | 'Í' | 'Ò'..='Õ' | 'Ù' | 'Ú' | 'Ý'
        | 'à'..='ã' | 'è'..='ê' | 'ì' | 'í' | 'ò'..='õ' | 'ù' | 'ú' | 'ý'
        | 'Ă' | 'ă' | 'Đ' | 'đ' | 'Ĩ' | 'ĩ' | 'Ũ' | 'ũ' | 'Ơ' | 'ơ' | 'Ư' | 'ư'
        | '\u{1EA0}'..='\u{1EF9}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tcvn3_converts_srs_ac47_sample() {
        let res = convert_tcvn3_to_unicode("Gi¸o ¸n tiÕng Anh");
        assert_eq!(res.text, "Giáo án tiếng Anh");
        assert!(res.confident);
    }

    #[test]
    fn vni_converts_vietnamese_sample() {
        let res = convert_vni_to_unicode("Giaùo aùn tieáng Anh lôùp 3 - Ñôn vò 5");
        assert_eq!(res.text, "Giáo án tiếng Anh lớp 3 - Đơn vị 5");
        assert!(res.confident);
    }
}
