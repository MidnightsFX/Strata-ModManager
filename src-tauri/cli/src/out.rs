use console::{measure_text_width, style, Term};
use serde::Serialize;
use std::io::Write;

/// Why a command stopped, which picks the exit code.
#[derive(Debug, PartialEq, Eq)]
pub enum Fail {
    Error(String),
    Usage(String),
    /// Only the user can go on: a download on a site, an installer's choices, a question.
    Needs(String),
    Partly(String),
}

impl Fail {
    pub fn code(&self) -> u8 {
        match self {
            Fail::Error(_) => 1,
            Fail::Usage(_) => 2,
            Fail::Needs(_) => 3,
            Fail::Partly(_) => 4,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Fail::Error(m) | Fail::Usage(m) | Fail::Needs(m) | Fail::Partly(m) => m,
        }
    }
}

impl From<String> for Fail {
    fn from(m: String) -> Self {
        Fail::Error(m)
    }
}

impl From<&str> for Fail {
    fn from(m: &str) -> Self {
        Fail::Error(m.to_string())
    }
}

pub type Done = Result<(), Fail>;

/// Results go to stdout; notes, warnings and progress to stderr, as JSON lines with `--json`.
#[derive(Clone, Copy)]
pub struct Out {
    pub json: bool,
    pub quiet: bool,
}

impl Out {
    pub fn line(&self, text: impl AsRef<str>) {
        if !self.json {
            print(text.as_ref());
        }
    }

    pub fn json<T: Serialize + ?Sized>(&self, value: &T) {
        if self.json {
            print(&serde_json::to_string_pretty(value).unwrap_or_default());
        }
    }

    pub fn note(&self, text: impl AsRef<str>) {
        if self.json {
            json_line(&serde_json::json!({ "event": "note", "message": text.as_ref() }));
        } else if !self.quiet {
            eprintln!("{}", text.as_ref());
        }
    }

    pub fn warn(&self, text: impl AsRef<str>) {
        let text = with_hint(text.as_ref());
        if self.json {
            json_line(&serde_json::json!({ "event": "warning", "message": text }));
        } else {
            eprintln!("{} {text}", style("warning:").yellow().bold());
        }
    }
}

/// The core's messages send people to the window's Settings for a missing key; adds the command
/// that saves it from here.
pub fn with_hint(message: &str) -> String {
    for (key, service) in [("Nexus Mods API key in Settings", "nexus"), ("CurseForge API key in Settings", "curseforge"), ("Steam Web API key in Settings", "steam")] {
        if message.contains(key) {
            return format!("{message} From the command line: strata-cli auth {service}");
        }
    }
    message.to_string()
}

/// Ignores a closed stdout, as when the output is piped into `head`.
pub fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
}

pub fn json_line(value: &serde_json::Value) {
    eprintln!("{value}");
}

const MAX_COLUMN: usize = 48;

/// Lines up `rows` under `header`. On a terminal the last column is cut to the window's width.
pub fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let cols = header.len();
    let mut widths: Vec<usize> = header.iter().map(|h| measure_text_width(h)).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate().take(cols) {
            widths[i] = widths[i].max(measure_text_width(c).min(MAX_COLUMN));
        }
    }
    let room = Term::stdout().size_checked().map(|(_, w)| w as usize);
    let line = |cells: Vec<String>| {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                match room {
                    Some(w) if measure_text_width(&s) + 10 < w => s.push_str(&cut(c, w - measure_text_width(&s) - 1)),
                    _ => s.push_str(c),
                }
            } else {
                let c = cut(c, widths[i]);
                s.push_str(&c);
                s.push_str(&" ".repeat(widths[i] - measure_text_width(&c) + 2));
            }
        }
        s.trim_end().to_string()
    };
    let mut out = vec![line(header.iter().map(|h| style(h).bold().to_string()).collect())];
    out.extend(rows.iter().map(|r| line(r.clone())));
    out.join("\n")
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u + 1 < UNITS.len() {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

fn cut(text: &str, width: usize) -> String {
    if measure_text_width(text) <= width {
        return text.to_string();
    }
    let mut s = String::new();
    for c in text.chars() {
        if measure_text_width(&s) + measure_text_width(&c.to_string()) + 1 > width {
            break;
        }
        s.push(c);
    }
    s + "…"
}

pub fn mods(n: usize) -> String {
    if n == 1 {
        "1 mod".into()
    } else {
        format!("{n} mods")
    }
}

pub fn count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

pub fn date(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(1_709_251_200), "2024-03-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1_234_567), "1.2 MB");
        assert_eq!(count(12_345), "12.3k");
        assert_eq!(cut("off", 3), "off");
        assert_eq!(cut("Default", 4), "Def…");
    }

    #[test]
    fn exit_codes() {
        let codes: Vec<u8> = [Fail::Error("".into()), Fail::Usage("".into()), Fail::Needs("".into()), Fail::Partly("".into())].iter().map(Fail::code).collect();
        assert_eq!(codes, [1, 2, 3, 4]);
    }
}
