//! The Markdown answers use, as lines of styled runs: headings, bullets, numbered steps, code,
//! bold and italic. Links keep only their text: an answer gives the user nothing to open.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Body,
    Heading,
    /// A bullet or numbered item this many levels in; its mark is the first run.
    Item(usize),
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub runs: Vec<(String, Style)>,
}

pub fn lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut fenced = false;
    for raw in text.lines() {
        let t = raw.trim_start();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            out.push(Line { kind: Kind::Code, runs: vec![(raw.to_owned(), Style { code: true, ..Style::default() })] });
            continue;
        }
        let level = (raw.len() - t.len()) / 2;
        let hashes = t.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push(Line { kind: Kind::Heading, runs: runs(t[hashes..].trim(), Style { bold: true, ..Style::default() }) });
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m)) {
            out.push(item(level, "•", rest));
        } else if let Some((n, rest)) = t.split_once(". ").filter(|(n, _)| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())) {
            out.push(item(level, &format!("{n}."), rest));
        } else {
            out.push(Line { kind: Kind::Body, runs: runs(t.trim_end(), Style::default()) });
        }
    }
    out
}

fn item(level: usize, mark: &str, rest: &str) -> Line {
    let mut r = vec![(format!("{mark} "), Style::default())];
    r.extend(runs(rest.trim_end(), Style::default()));
    Line { kind: Kind::Item(level.min(4)), runs: r }
}

fn runs(text: &str, base: Style) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut push = |s: &str, style: Style| match out.last_mut() {
        _ if s.is_empty() => {}
        Some((last, st)) if *st == style => last.push_str(s),
        _ => out.push((s.to_owned(), style)),
    };
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        // a mark counts only when its partner follows, so a lone * or ` stays text
        let marked = [("**", true, false, false), ("__", true, false, false), ("`", false, false, true), ("*", false, true, false)].into_iter().find_map(
            |(m, bold, italic, code)| {
                let inner = rest.strip_prefix(m)?;
                let end = closing(inner, m).filter(|e| *e > 0 && !inner.starts_with(' '))?;
                Some((&inner[..end], &inner[end + m.len()..], Style { bold: base.bold || bold, italic: base.italic || italic, code: base.code || code }))
            },
        );
        if let Some((inner, after, style)) = marked {
            // bold inside italic and the other way round; code is as written
            if style.code {
                push(inner, style);
            } else {
                for (t, s) in runs(inner, style) {
                    push(&t, s);
                }
            }
            rest = after;
            continue;
        }
        if let Some((label, after)) = link(rest) {
            push(label, base);
            rest = after;
            continue;
        }
        push(&rest[..c.len_utf8()], base);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Where the mark `m` closes in `s`. A lone `*` is not half of a `**`.
fn closing(s: &str, m: &str) -> Option<usize> {
    if m != "*" {
        return s.find(m);
    }
    let mut at = 0;
    while let Some(i) = s[at..].find('*').map(|i| i + at) {
        let stars = s[i..].bytes().take_while(|b| *b == b'*').count();
        // three close the bold inside and then this
        match stars {
            1 => return Some(i),
            3 => return Some(i + 2),
            n => at = i + n,
        }
    }
    None
}

/// `[label](address)` at the start: the label and what follows.
fn link(s: &str) -> Option<(&str, &str)> {
    let (label, tail) = s.strip_prefix('[')?.split_once("](")?;
    let (_, after) = tail.split_once(')')?;
    (!label.contains('[')).then_some((label, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(l: &Line) -> String {
        l.runs.iter().map(|r| r.0.as_str()).collect()
    }

    #[test]
    fn an_answer_reads_as_styled_lines() {
        let l = lines("## Passos\n1. Abra **Movimento**\n   - use `Ctrl+Z`\n\n```\nlet x = *1;\n```\nVeja [aqui](http://x.y)");
        assert_eq!(l.iter().map(|l| l.kind).collect::<Vec<_>>(), [Kind::Heading, Kind::Item(0), Kind::Item(1), Kind::Body, Kind::Code, Kind::Body]);
        assert!(l[1].runs.iter().any(|(t, s)| t == "Movimento" && s.bold));
        assert!(l[2].runs.iter().any(|(t, s)| t == "Ctrl+Z" && s.code));
        assert_eq!(plain(&l[4]), "let x = *1;");
        assert_eq!(plain(&l[5]), "Veja aqui", "the address is dropped");
    }

    #[test]
    fn bold_sits_inside_italic() {
        for (t, bold) in [("*(veja **Um**, **Dois** e fim.)*", "Um"), ("*fim **Três***", "Três")] {
            let l = &lines(t)[0];
            assert!(!plain(l).contains('*') && l.runs.iter().all(|(_, s)| s.italic), "{l:?}");
            assert!(l.runs.iter().any(|(r, s)| r == bold && s.bold), "{l:?}");
        }
    }

    #[test]
    fn half_written_marks_stay_text() {
        for t in ["2 * 3 * 4", "**bol", "`abc", "[a](b", "*", "**", "é*ã", "1.", "#", "a ** b ** c"] {
            assert_eq!(lines(t).iter().map(plain).collect::<String>().replace('*', ""), t.replace('*', ""), "{t}");
        }
    }
}
