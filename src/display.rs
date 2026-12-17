/// Single-line display of untrusted text, including Git references and errors.
pub fn safe_line(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut safe: String = chars.by_ref().take(limit).map(|c| {
        if c.is_control() || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            '�'
        } else {
            c
        }
    }).collect();
    if chars.next().is_some() {
        safe.push('…');
    }
    safe
}
