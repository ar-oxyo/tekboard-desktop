//! A small text PDF, written without any library: the HUB project's dossier (built by the
//! window from what the student recorded) laid out on A4 pages with the PDF base fonts
//! (Helvetica, regular, bold and italic, WinAnsi encoding). It understands the few Markdown
//! marks the dossier uses: `#` and `##` headings, `- ` bullets, `> ` a quote, `_…_` a note in
//! italics, `**…**` (the marks are dropped). Characters outside WinAnsi are first written
//! the closest way it can (`fold`: Latin letters without their accent, arrows as `->`, odd
//! spaces and dashes as plain ones); what is left (emoji, other scripts) becomes `?`.

const PAGE_W: f64 = 595.0;
const PAGE_H: f64 = 842.0;
const MARGIN: f64 = 56.0;
/// The dossier is short: past this many pages, the rest is left out (and said so).
pub const MAX_PAGES: usize = 60;

/// Helvetica advance widths (per 1000 units) for ASCII 32..=126.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278,
    278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Font {
    Regular,
    Bold,
    Italic,
}

impl Font {
    fn name(self) -> &'static str {
        match self {
            Font::Regular => "F1",
            Font::Bold => "F2",
            Font::Italic => "F3",
        }
    }
}

/// The byte WinAnsi gives a character, `?` when it has none.
fn win_ansi(c: char) -> u8 {
    match c {
        ' '..='~' => c as u8,
        '\u{a0}'..='\u{ff}' => c as u32 as u8,
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        '\u{202f}' => 0xA0,
        _ => b'?',
    }
}

/// Latin Extended-A letters (and the Romanian comma letters), each with its base letter.
const FOLD_LATIN: [(&str, &str); 2] = [
    ("ĀāĂăĄąĆćĈĉĊċČčĎďĐđĒēĔĕĖėĘęĚěĜĝĞğĠġĢģĤĥĦħĨĩĪīĬĭĮįİıĴĵĶķĹĺĻļĽľĿŀŁłŃńŅņŇňŌōŎŏŐőŔŕŖŗŘřŚśŜŝŞşŤťŦŧŨũŪūŬŭŮůŰűŲųŴŵŶŷŹźŻżȘșȚț", ""),
    ("AaAaAaCcCcCcCcDdDdEeEeEeEeEeGgGgGgGgHhHhIiIiIiIiIiJjKkLlLlLlLlLlNnNnNnOoOoOoRrRrRrSsSsSsTtTtUuUuUuUuUuUuWwYyZzZzSsTt", ""),
];

/// A character WinAnsi lacks, written the closest way it can; `None` when it has its own byte
/// or no close spelling (it then prints as `?`).
fn fold_char(c: char) -> Option<&'static str> {
    if win_ansi(c) != b'?' || c == '?' {
        return None;
    }
    let from = FOLD_LATIN[0].0;
    if let Some(i) = from.chars().position(|x| x == c) {
        let to = FOLD_LATIN[1].0;
        return Some(&to[i..i + 1]);
    }
    Some(match c {
        '\u{2000}'..='\u{200a}' | '\u{205f}' | '\u{3000}' | '\t' => " ",
        '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{fe0f}' => "",
        '‐' | '‑' | '‒' | '−' => "-",
        '‛' | '′' => "'",
        '‟' | '″' => "\"",
        '→' | '⟶' => "->",
        '←' | '⟵' => "<-",
        '↔' => "<->",
        '⇒' => "=>",
        '≤' => "<=",
        '≥' => ">=",
        '≠' => "!=",
        '≈' => "~",
        '✓' | '✔' => "OK",
        '◦' | '▪' | '‣' | '●' => "\u{2022}",
        _ => return None,
    })
}

/// The text with every character WinAnsi lacks written the closest way it can (see `fold_char`).
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match fold_char(c) {
            Some(s) => out.push_str(s),
            None => out.push(c),
        }
    }
    out
}

fn width(s: &str, size: f64, font: Font) -> f64 {
    let units: f64 = s.chars().map(|c| if (' '..='~').contains(&c) { HELVETICA[c as usize - 32] as f64 } else { 556.0 }).sum();
    units * size / 1000.0 * if font == Font::Bold { 1.06 } else { 1.0 }
}

/// Splits a paragraph into lines no wider than `max` points (a word longer than a line is cut).
fn wrap(text: &str, size: f64, font: Font, max: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if width(&candidate, size, font) <= max {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        let mut piece = String::new();
        for c in word.chars() {
            piece.push(c);
            if width(&piece, size, font) > max {
                piece.pop();
                lines.push(std::mem::take(&mut piece));
                piece.push(c);
            }
        }
        line = piece;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn pdf_string(s: &str) -> String {
    let mut out = String::from("(");
    for b in s.chars().map(win_ansi) {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            32..=126 => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push(')');
    out
}

fn strip_marks(s: &str) -> String {
    s.replace("**", "").replace('`', "")
}

struct Layout {
    pages: Vec<String>,
    page: String,
    y: f64,
    truncated: bool,
}

impl Layout {
    fn new() -> Self {
        Layout { pages: Vec::new(), page: String::new(), y: PAGE_H - MARGIN, truncated: false }
    }

    fn break_page(&mut self) {
        self.pages.push(std::mem::take(&mut self.page));
        self.y = PAGE_H - MARGIN;
    }

    fn line(&mut self, text: &str, x: f64, size: f64, font: Font, grey: bool, mark: Option<&str>) {
        if self.truncated {
            return;
        }
        if self.y - size < MARGIN {
            if self.pages.len() + 1 >= MAX_PAGES {
                self.truncated = true;
                return;
            }
            self.break_page();
        }
        self.y -= size * 1.35;
        let colour = if grey { "0.35 g" } else { "0 g" };
        if let Some(m) = mark {
            self.page.push_str(&format!("BT {colour} /{} {size} Tf {:.1} {:.1} Td {} Tj ET\n", font.name(), x - 11.0, self.y, pdf_string(m)));
        }
        self.page.push_str(&format!("BT {colour} /{} {size} Tf {x:.1} {:.1} Td {} Tj ET\n", font.name(), self.y, pdf_string(text)));
    }

    fn gap(&mut self, points: f64) {
        if self.y < PAGE_H - MARGIN {
            self.y -= points;
        }
    }

    fn paragraph(&mut self, text: &str, indent: f64, size: f64, font: Font, grey: bool, first: Option<&str>) {
        let max = PAGE_W - 2.0 * MARGIN - indent;
        for (i, l) in wrap(text, size, font, max).iter().enumerate() {
            self.line(l, MARGIN + indent, size, font, grey, if i == 0 { first } else { None });
        }
    }
}

/// The PDF of a dossier written in the small Markdown above. Always at least one page.
pub fn from_markdown(md: &str) -> Vec<u8> {
    let md = fold(md);
    let mut lay = Layout::new();
    for raw in md.lines() {
        let l = raw.trim_end();
        let t = l.trim_start();
        if t.is_empty() {
            lay.gap(5.0);
        } else if let Some(h) = t.strip_prefix("# ") {
            lay.paragraph(&strip_marks(h), 0.0, 20.0, Font::Bold, false, None);
            lay.gap(6.0);
        } else if let Some(h) = t.strip_prefix("## ") {
            lay.gap(8.0);
            lay.paragraph(&strip_marks(h), 0.0, 13.0, Font::Bold, false, None);
            lay.gap(2.0);
        } else if let Some(b) = t.strip_prefix("- ") {
            lay.paragraph(&strip_marks(b), 14.0, 10.5, Font::Regular, false, Some("•"));
        } else if let Some(q) = t.strip_prefix("> ") {
            lay.paragraph(&strip_marks(q), 12.0, 12.0, Font::Italic, false, None);
        } else if t.len() > 2 && t.starts_with('_') && t.ends_with('_') {
            lay.paragraph(&strip_marks(&t[1..t.len() - 1]), 0.0, 9.0, Font::Italic, true, None);
        } else {
            lay.paragraph(&strip_marks(t), 0.0, 10.5, Font::Regular, false, None);
        }
    }
    if lay.truncated {
        // The last page is full: the cut is marked in its bottom margin.
        lay.page.push_str(&format!("BT 0.35 g /{} 10.5 Tf {MARGIN:.1} {:.1} Td {} Tj ET\n", Font::Italic.name(), MARGIN - 24.0, pdf_string("[…]")));
    }
    lay.pages.push(std::mem::take(&mut lay.page));
    write(&lay.pages)
}

fn write(pages: &[String]) -> Vec<u8> {
    let n = pages.len();
    // Objects: 1 catalog, 2 pages, 3-5 fonts, then a page and its content for each page.
    let mut bodies: Vec<String> = Vec::new();
    bodies.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 6 + i * 2)).collect();
    bodies.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")));
    for base in ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique"] {
        bodies.push(format!("<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>"));
    }
    for (i, content) in pages.iter().enumerate() {
        bodies.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {} 0 R >>", 7 + i * 2));
        bodies.push(format!("<< /Length {} >>\nstream\n{content}endstream", content.len()));
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, b) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{b}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf).into_owned()
    }

    #[test]
    fn a_dossier_becomes_a_well_formed_pdf_with_its_text() {
        let pdf = from_markdown("# Covoit'Tek\n\n> Le covoiturage (entre étudiants)\n\n## Problème\n\nLes trajets à vide.\n\n- [x] Maquette\n- Prototype\n\n_Synthèse générée par TekBoard._\n");
        let s = text(&pdf);
        assert!(s.starts_with("%PDF-1.4") && s.trim_end().ends_with("%%EOF"));
        assert!(s.contains("/Count 1") && s.contains("/BaseFont /Helvetica-Bold") && s.contains("/WinAnsiEncoding"));
        assert!(s.contains("(Covoit'Tek)"), "{s}");
        assert!(s.contains("\\(entre \\351tudiants\\)"), "parentheses escaped, é in WinAnsi: {s}");
        // The cross-reference table points at each object.
        let xref: usize = s.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        // Offsets count bytes (the header holds four non-ASCII ones).
        assert_eq!(&pdf[xref..xref + 4], b"xref");
        let table = String::from_utf8_lossy(&pdf[xref..]).into_owned();
        let first: usize = table.lines().nth(3).unwrap()[..10].parse().unwrap();
        assert_eq!(&pdf[first..first + 7], b"1 0 obj");
    }

    #[test]
    fn long_text_wraps_and_flows_onto_new_pages() {
        let para = "mot ".repeat(400);
        let pdf = text(&from_markdown(&format!("# Titre\n\n{para}\n\n{para}\n\n{para}")));
        let count: usize = pdf.split("/Count ").nth(1).unwrap().split(' ').next().unwrap().trim_end_matches('>').trim().parse().unwrap();
        assert!(count >= 2, "{count} page(s)");
        let lines = wrap(&para, 10.5, Font::Regular, PAGE_W - 2.0 * MARGIN);
        assert!(lines.len() > 10 && lines.iter().all(|l| width(l, 10.5, Font::Regular) <= PAGE_W - 2.0 * MARGIN));
        assert_eq!(wrap(&"x".repeat(300), 10.5, Font::Regular, 100.0).iter().map(|l| l.len()).sum::<usize>(), 300, "a word longer than a line is cut, never lost");
    }

    #[test]
    fn what_winansi_cannot_print_becomes_a_question_mark_and_pages_are_bounded() {
        assert_eq!(win_ansi('é'), 0xE9);
        assert_eq!(win_ansi('’'), 0x92);
        assert_eq!(win_ansi('漢'), b'?');
        assert_eq!((win_ansi('š'), win_ansi('™')), (0x9A, 0x99));
        assert_eq!(fold("Łódź → Ștefan ≥ 2\u{a0}ans, cœur 🚀"), "Lódz -> Stefan >= 2\u{a0}ans, cœur 🚀");
        assert!(text(&from_markdown("Gdańsk → prêt")).contains("(Gdansk -> pr\\352t)"), "folded before it is laid out");
        assert_eq!(pdf_string("a\\b"), "(a\\\\b)");
        let huge = "ligne\n".repeat(20_000);
        let pdf = text(&from_markdown(&huge));
        assert!(pdf.contains(&format!("/Count {MAX_PAGES}")));
        assert!(pdf.contains("([\\205])"), "the cut is said");
        assert!(text(&from_markdown("")).contains("/Count 1"), "an empty dossier is still one page");
    }
}
