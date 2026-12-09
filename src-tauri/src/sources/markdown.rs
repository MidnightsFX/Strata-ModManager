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

/// Nexus Mods descriptions: BBCode mixed with HTML, whose own `<br />` tags break the lines.
pub fn bbcode_to_html(src: &str) -> String {
    sanitize(&render(&tokenize(src, false), false))
}

/// Steam Workshop descriptions, which RimWorld mods also copy into their `About.xml`: BBCode in
/// plain text, where every line break counts, `<` is only a character and bare web addresses are
/// links, as on the Workshop page.
pub fn workshop_to_html(src: &str) -> String {
    let src = src.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    sanitize(&render(&tokenize(&src, true), true))
}

enum Tok<'a> {
    Text { text: &'a str, autolink: bool },
    /// `block`: the element breaks the line itself, so line breaks right beside it are dropped,
    /// as Steam does. Without that, every `[*]` and `[/h2]` would leave an empty line behind.
    Html { html: String, block: bool },
}

#[derive(Default)]
struct Tokens<'a> {
    toks: Vec<Tok<'a>>,
    sizes: Vec<&'static str>,
    lists: Vec<&'static str>,
    links: usize,
    tables: usize,
    cells: usize,
}

impl<'a> Tokens<'a> {
    fn text(&mut self, text: &'a str) {
        // The browser moves anything between a table's rows or cells out in front of the table.
        if text.is_empty() || (self.tables > self.cells && text.trim().is_empty()) {
            return;
        }
        self.toks.push(Tok::Text { text, autolink: self.links == 0 });
    }

    fn inline(&mut self, html: impl Into<String>) {
        self.toks.push(Tok::Html { html: html.into(), block: false });
    }

    fn block(&mut self, html: impl Into<String>) {
        self.toks.push(Tok::Html { html: html.into(), block: true });
    }
}

/// Splits BBCode into text and tags turned into HTML. A tag it doesn't know stays as text.
/// `escape`: the text is plain text, so the insides of `[code]` are escaped too.
fn tokenize(src: &str, escape: bool) -> Vec<Tok<'_>> {
    let mut t = Tokens::default();
    let mut rest = src;
    while let Some(start) = rest.find('[') {
        t.text(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(']') else {
            rest = after;
            break;
        };
        let tag = &after[1..end];
        let name_len = tag.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(tag.len());
        let name = tag[..name_len].to_ascii_lowercase();
        // `[url=…]` has an argument; the options of `[table noborder=1]` are ignored.
        let arg = tag[name_len..].strip_prefix('=').map(|a| a.trim().trim_matches(['"', '\'']));
        // For tags whose contents are not BBCode: the contents, and where the closing tag ends.
        let body = || {
            let close = format!("[/{name}]");
            let tail = &after[end + 1..];
            tail.to_ascii_lowercase().find(&close).map(|i| (&tail[..i], end + 1 + i + close.len()))
        };
        let mut consumed = end + 1;
        match (name.as_str(), arg) {
            ("b" | "/b" | "i" | "/i" | "u" | "/u" | "s" | "/s", _) => t.inline(format!("<{name}>")),
            ("strike", _) => t.inline("<s>"),
            ("/strike", _) => t.inline("</s>"),
            ("h1" | "/h1" | "h2" | "/h2" | "h3" | "/h3", _) => t.block(format!("<{name}>")),
            ("heading", _) => t.block("<h3>"),
            ("/heading", _) => t.block("</h3>"),
            ("size", Some(n)) => {
                let h = match n.parse::<u32>().unwrap_or(3) {
                    6.. => "h2",
                    5 => "h3",
                    4 => "h4",
                    _ => "span",
                };
                t.sizes.push(h);
                if h == "span" {
                    t.inline("<span>")
                } else {
                    t.block(format!("<{h}>"))
                }
            }
            ("/size", _) => match t.sizes.pop().unwrap_or("span") {
                "span" => t.inline("</span>"),
                h => t.block(format!("</{h}>")),
            },
            ("color" | "font" | "highlight", _) => t.inline("<span>"),
            ("/color" | "/font" | "/highlight", _) => t.inline("</span>"),
            ("center" | "left" | "right" | "justify", _) => t.block("<div>"),
            ("/center" | "/left" | "/right" | "/justify", _) => t.block("</div>"),
            ("quote", _) => t.block("<blockquote>"),
            ("/quote", _) => t.block("</blockquote>"),
            ("spoiler", _) => t.block("<details><summary>Spoiler</summary>"),
            ("/spoiler", _) => t.block("</details>"),
            ("list", None) => {
                t.lists.push("ul");
                t.block("<ul>")
            }
            ("list", Some(_)) | ("olist", _) => {
                t.lists.push("ol");
                t.block("<ol>")
            }
            ("/list" | "/olist", _) => {
                let list = t.lists.pop().unwrap_or("ul");
                t.block(format!("</{list}>"))
            }
            ("*", _) => t.block("<li>"),
            ("table", _) => {
                t.tables += 1;
                t.block("<table>")
            }
            ("/table", _) => {
                t.tables = t.tables.saturating_sub(1);
                t.block("</table>")
            }
            ("tr" | "/tr", _) => t.block(format!("<{name}>")),
            ("td" | "th", _) => {
                t.cells += 1;
                t.block(format!("<{name}>"))
            }
            ("/td" | "/th", _) => {
                t.cells = t.cells.saturating_sub(1);
                t.block(format!("<{name}>"))
            }
            ("hr" | "line", _) => t.block("<hr>"),
            // Steam writes `[hr][/hr]`.
            ("/hr" | "/line", _) => t.block(""),
            ("url", Some(href)) => {
                t.links += 1;
                t.inline(format!("<a href=\"{}\">", attr(href)))
            }
            ("/url", _) => {
                t.links = t.links.saturating_sub(1);
                t.inline("</a>")
            }
            ("previewyoutube", Some(id)) => t.inline(youtube(id.split(';').next().unwrap_or(id))),
            ("/previewyoutube", _) => {}
            ("code", _) => match body() {
                Some((inner, used)) => {
                    consumed = used;
                    let inner = inner.trim_matches('\n');
                    t.block(format!("<pre><code>{}</code></pre>", if escape { esc(inner) } else { inner.to_string() }));
                }
                None => t.block("<pre><code>"),
            },
            ("/code", _) => t.block("</code></pre>"),
            ("url" | "img" | "youtube" | "noparse", None) if body().is_some() => {
                let (inner, used) = body().unwrap_or_default();
                consumed = used;
                match name.as_str() {
                    "img" => t.inline(format!("<img src=\"{}\">", attr(inner.trim()))),
                    "youtube" => t.inline(youtube(inner.trim())),
                    "url" => t.inline(format!("<a href=\"{0}\">{0}</a>", attr(inner.trim()))),
                    _ => t.toks.push(Tok::Text { text: inner, autolink: false }),
                }
            }
            _ => {
                t.text(&after[..1]);
                consumed = 1;
            }
        }
        rest = &after[consumed..];
    }
    t.text(rest);
    t.toks
}

/// Joins the pieces. `lines`: the text is plain text, whose line breaks are kept.
fn render(toks: &[Tok], lines: bool) -> String {
    let breaks_line = |t: Option<&Tok>| match t {
        None => true,
        Some(Tok::Html { block, .. }) => *block,
        Some(Tok::Text { .. }) => false,
    };
    let mut out = String::new();
    for (k, tok) in toks.iter().enumerate() {
        match tok {
            Tok::Html { html, .. } => out.push_str(html),
            Tok::Text { text, .. } if !lines => out.push_str(text),
            Tok::Text { text, autolink } => {
                let mut text = *text;
                if breaks_line(k.checked_sub(1).and_then(|i| toks.get(i))) {
                    text = text.trim_start();
                }
                if breaks_line(toks.get(k + 1)) {
                    text = text.trim_end();
                }
                plain_text(text, *autolink, &mut out);
            }
        }
    }
    out
}

/// Plain text as HTML, with its line breaks. More than one empty line in a row is cut to one:
/// descriptions written for the wide Workshop page space their sections out a lot.
fn plain_text(text: &str, autolink: bool, out: &mut String) {
    let mut breaks = 0;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            breaks += 1;
            if breaks <= 2 {
                out.push_str("<br>");
            }
        }
        if !line.trim().is_empty() {
            breaks = 0;
        }
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if autolink && (rest.starts_with("https://") || rest.starts_with("http://")) {
                let len = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '[' | ']')).unwrap_or(rest.len());
                let open = rest[..len].contains('(');
                let url = rest[..len].trim_end_matches(|c: char| ".,;:!?'".contains(c) || (c == ')' && !open));
                out.push_str(&format!("<a href=\"{0}\">{0}</a>", attr(url)));
                rest = &rest[url.len()..];
                continue;
            }
            if let Some((len, html)) = rich_text(rest) {
                out.push_str(&html);
                rest = &rest[len..];
                continue;
            }
            match c {
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '&' => out.push_str("&amp;"),
                _ => out.push(c),
            }
            rest = &rest[c.len_utf8()..];
        }
    }
}

/// The Unity rich text tags RimWorld mods write in their descriptions, which the game shows in
/// its mod list: bold and italics are kept, colours and sizes dropped.
fn rich_text(s: &str) -> Option<(usize, String)> {
    let end = s.strip_prefix('<')?.find('>').filter(|&e| e < 64)? + 1;
    let inner = &s[1..end];
    let (close, inner) = match inner.strip_prefix('/') {
        Some(i) => ("/", i),
        None => ("", inner),
    };
    let name_len = inner.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(inner.len());
    let name = inner[..name_len].to_ascii_lowercase();
    match name.as_str() {
        "b" | "i" if name_len == inner.len() => Some((end + 1, format!("<{close}{name}>"))),
        "color" | "size" | "material" | "quad" => Some((end + 1, String::new())),
        _ => None,
    }
}

fn youtube(id: &str) -> String {
    format!("<a href=\"https://www.youtube.com/watch?v={}\">A video on YouTube</a>", attr(id))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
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

    #[test]
    fn workshop_description() {
        // Shaped like the About.xml of Mlie's mods, which RimWorld players see most.
        let src = "[img]https://a.b/Info.png[/img]\nUpdate of https://a.b/mod?id=1.\n\n[table]\n    [tr][td][url=https://a.b/d][img]https://a.b/D.png[/img][/url][/td]\n    [/tr]\n[/table]\n\t\n[h2][b]Rebalances stone.[/b][/h2]\n\n\n\n[img]https://a.b/x.png[/img]\n\nLine one\nLine two\n- a dash\n\n[h3][b]Savegames:[/b][/h3]\n[list][*]Adding: Safe\n[*]Removing: Safe\n[/list]\n\n[quote][url=https://a.b/c]Collection[/url][/quote]\nText [hr][/hr] [olist][*]x[/olist] [list=1][*]y[/list]";
        let h = workshop_to_html(src);
        assert!(h.starts_with(r#"<img src="https://a.b/Info.png"><br>Update of <a href="https://a.b/mod?id=1""#), "{h}");
        assert!(h.contains(">https://a.b/mod?id=1</a>.<table>"), "{h}");
        assert!(h.contains(r#"<td><a href="https://a.b/d" rel="noopener noreferrer"><img src="https://a.b/D.png"></a></td>"#), "{h}");
        assert!(!h.contains("<br></td>") && !h.contains("<br><tr>"), "{h}");
        assert!(h.contains("</table><h2><b>Rebalances stone.</b></h2><img"), "{h}");
        assert!(h.contains(r#"<img src="https://a.b/x.png"><br><br>Line one<br>Line two<br>- a dash<h3>"#), "{h}");
        assert!(h.contains("<ul><li>Adding: Safe</li><li>Removing: Safe</li></ul>"), "{h}");
        assert!(h.contains("<blockquote><a href=\"https://a.b/c\" rel=\"noopener noreferrer\">Collection</a></blockquote>Text"), "{h}");
        assert!(h.contains("<hr>") && !h.contains("[/hr]"), "{h}");
        assert!(h.contains("<ol><li>x</li></ol>") && h.contains("<ol><li>y</li></ol>"), "{h}");
    }

    #[test]
    fn workshop_text_is_text() {
        let h = workshop_to_html("<color=#ff0000>Red</color> and <b>bold</b> <size=20>big</size>\na < b & c <script>x</script>\n[noparse][b]as is[/b] https://a.b[/noparse] [code]if a < b [b]\n[/code] [previewyoutube=abc123;full][/previewyoutube] [table noborder=1][tr][th]h[/th][/tr][/table]");
        assert!(h.starts_with("Red and <b>bold</b> big<br>a &lt; b &amp; c &lt;script&gt;x&lt;/script&gt;"), "{h}");
        assert!(h.contains("[b]as is[/b] https://a.b"), "{h}");
        assert!(h.contains("<pre><code>if a &lt; b [b]</code></pre>"), "{h}");
        assert!(h.contains(r#"<a href="https://www.youtube.com/watch?v=abc123""#), "{h}");
        assert!(h.contains("<th>h</th>"), "{h}");
    }

    #[test]
    fn links_end_before_punctuation() {
        let h = workshop_to_html("See https://a.b/wiki/X_(y), or (https://a.b/z).");
        assert!(h.contains(r#"<a href="https://a.b/wiki/X_(y)""#), "{h}");
        assert!(h.contains(r#"(<a href="https://a.b/z" rel="noopener noreferrer">https://a.b/z</a>)."#), "{h}");
    }
}
