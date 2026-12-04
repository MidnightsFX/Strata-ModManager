//! Mod READMEs, changelogs and descriptions as HTML that is safe to put in the page.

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

/// Nexus and Workshop descriptions mix BBCode and HTML; this turns the BBCode into HTML and sanitizes all of it.
pub fn bbcode_to_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + src.len() / 4);
    let mut rest = src;
    let mut open_heading: Vec<&'static str> = Vec::new();
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(']') else {
            out.push_str(after);
            rest = "";
            break;
        };
        let tag = &after[1..end];
        let (name, arg) = match tag.split_once('=') {
            Some((n, a)) => (n.trim().to_ascii_lowercase(), Some(a.trim().trim_matches(['"', '\'']))),
            None => (tag.trim().to_ascii_lowercase(), None),
        };
        let mut consumed = end + 1;
        let html: Option<String> = match (name.as_str(), arg) {
            ("b", _) => Some("<b>".into()),
            ("/b", _) => Some("</b>".into()),
            ("i", _) => Some("<i>".into()),
            ("/i", _) => Some("</i>".into()),
            ("u", _) => Some("<u>".into()),
            ("/u", _) => Some("</u>".into()),
            ("s", _) => Some("<s>".into()),
            ("/s", _) => Some("</s>".into()),
            ("size", Some(n)) => {
                let h = match n.parse::<u32>().unwrap_or(3) {
                    6.. => "h2",
                    5 => "h3",
                    4 => "h4",
                    _ => "span",
                };
                open_heading.push(h);
                Some(format!("<{h}>"))
            }
            ("/size", _) => Some(format!("</{}>", open_heading.pop().unwrap_or("span"))),
            ("heading", _) => Some("<h3>".into()),
            ("/heading", _) => Some("</h3>".into()),
            ("color" | "font" | "highlight", _) => Some("<span>".into()),
            ("/color" | "/font" | "/highlight", _) => Some("</span>".into()),
            ("center" | "left" | "right" | "justify", _) => Some("<div>".into()),
            ("/center" | "/left" | "/right" | "/justify", _) => Some("</div>".into()),
            ("quote", _) => Some("<blockquote>".into()),
            ("/quote", _) => Some("</blockquote>".into()),
            ("code", _) => Some("<pre><code>".into()),
            ("/code", _) => Some("</code></pre>".into()),
            ("spoiler", _) => Some("<details><summary>Spoiler</summary>".into()),
            ("/spoiler", _) => Some("</details>".into()),
            ("list", Some("1")) => Some("<ol>".into()),
            ("list", _) => Some("<ul>".into()),
            ("/list", _) => Some("</ul>".into()),
            ("*", _) => Some("<li>".into()),
            ("line" | "hr", _) => Some("<hr>".into()),
            ("url", Some(href)) => Some(format!("<a href=\"{}\">", attr(href))),
            ("/url", _) => Some("</a>".into()),
            ("url" | "img" | "youtube", None) => {
                let close = format!("[/{name}]");
                match after[end + 1..].to_ascii_lowercase().find(&close) {
                    Some(i) => {
                        let inner = after[end + 1..end + 1 + i].trim();
                        consumed = end + 1 + i + close.len();
                        Some(match name.as_str() {
                            "img" => format!("<img src=\"{}\">", attr(inner)),
                            "youtube" => format!("<a href=\"https://www.youtube.com/watch?v={}\">A video on YouTube</a>", attr(inner)),
                            _ => format!("<a href=\"{0}\">{0}</a>", attr(inner)),
                        })
                    }
                    None => None,
                }
            }
            _ => None,
        };
        match html {
            Some(h) => out.push_str(&h),
            None => {
                out.push('[');
                consumed = 1;
            }
        }
        rest = &after[consumed..];
    }
    out.push_str(rest);
    sanitize(&out)
}

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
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

    #[test]
    fn bbcode() {
        let h = bbcode_to_html("[size=5][b]Title[/b][/size]\n<br />Text [url=https://a.b]link[/url] [img]https://a.b/i.png[/img] [list][*]one[*]two[/list] [color=red]red[/color] [unknown]x [url=javascript:alert(1)]bad[/url]<script>x</script>");
        assert!(h.contains("<h3><b>Title</b></h3>"), "{h}");
        assert!(h.contains(r#"<a href="https://a.b""#));
        assert!(h.contains(r#"<img src="https://a.b/i.png">"#));
        assert!(h.contains("<li>one</li>"));
        assert!(h.contains("[unknown]x"));
        assert!(!h.contains("javascript") && !h.contains("<script"));
    }
}
