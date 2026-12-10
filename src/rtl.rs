//! Right-to-left text for terminals that neither join nor reorder Arabic
//! script. Without this, Persian lyrics print as disconnected letters in the
//! wrong order.

use unicode_bidi::{BidiInfo, Level};

/// True when `text` contains Arabic-script letters (Arabic, Persian, Urdu).
pub fn is_rtl_script(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c,
            '\u{0600}'..='\u{06FF}'   // Arabic
            | '\u{0750}'..='\u{077F}' // Arabic supplement
            | '\u{08A0}'..='\u{08FF}' // Arabic extended-A
            | '\u{FB50}'..='\u{FDFF}' // presentation forms A
            | '\u{FE70}'..='\u{FEFF}' // presentation forms B
        )
    })
}

/// Shapes the letters into their joined forms and reorders the line into
/// visual order, which is what a terminal drawing every character left to
/// right needs. Text without Arabic script is returned unchanged.
pub fn visual_line(text: &str) -> String {
    if text.is_empty() || !is_rtl_script(text) {
        return text.to_string();
    }
    reorder(&ar_reshaper::reshape_line(text))
}

fn reorder(text: &str) -> String {
    let bidi = BidiInfo::new(text, Some(Level::rtl()));
    let mut out = String::with_capacity(text.len());
    for para in &bidi.paragraphs {
        out.push_str(&bidi.reorder_line(para, para.range.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_presentation_form(c: char) -> bool {
        matches!(c, '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
    }

    #[test]
    fn leaves_latin_alone() {
        assert_eq!(visual_line("Come as you are"), "Come as you are");
        assert_eq!(visual_line(""), "");
        assert!(!is_rtl_script("Kiss Me Again"));
    }

    #[test]
    fn joins_persian_letters() {
        let out = visual_line("سلام");
        assert!(
            out.chars().all(is_presentation_form),
            "letters are not joined: {out:?}"
        );
        // Visual order: the final meem of "سلام" comes first on screen.
        assert_eq!(out.chars().next(), Some('\u{FEE1}'), "out = {out:?}");
    }

    #[test]
    fn reverses_reading_order() {
        // "اب" (alef, beh): on screen the beh's isolated form comes first.
        let out = visual_line("اب");
        assert_eq!(out, "\u{FE8F}\u{FE8D}", "out = {out:?}");
    }

    #[test]
    fn keeps_latin_words_inside_persian_lines() {
        let out = visual_line("ما new face هستیم");
        assert!(out.contains("new face"), "latin run broken: {out:?}");
    }
}
