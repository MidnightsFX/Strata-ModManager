//! Mod READMEs and changelogs as HTML that is safe to put in the page.

use pulldown_cmark::{html, Options, Parser};

pub fn to_html(markdown: &str) -> String {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut raw = String::new();
    html::push_html(&mut raw, Parser::new_ext(markdown.trim_start_matches('\u{feff}'), opts));
    sanitize(&raw)
}

/// Keeps formatting, links and images; drops scripts, styles, event handlers and anything that
/// could reach the app. Links are opened by the UI in the system browser.
pub fn sanitize(html: &str) -> String {
    ammonia::Builder::default()
        .url_schemes(["http", "https"].into_iter().collect())
        .link_rel(Some("noopener noreferrer"))
        .clean(html)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_and_strips_unsafe_parts() {
        let h = to_html("# Title\n\n<script>alert(1)</script>\n\n[x](javascript:alert(1)) [ok](https://a.b) ![i](https://a.b/i.png)\n\n| a | b |\n|---|---|\n| 1 | 2 |");
        assert!(h.contains("<h1>Title</h1>"));
        assert!(!h.contains("<script"));
        assert!(!h.contains("javascript:"));
        assert!(h.contains(r#"href="https://a.b""#));
        assert!(h.contains(r#"src="https://a.b/i.png""#));
        assert!(h.contains("<table>"));
    }
}
