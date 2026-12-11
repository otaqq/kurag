//! DocLang (the page markup of Granite Docling v2 models: `<doclang><text>…<formula>…</formula></text>…</doclang>`) to
//! Markdown, for OCR by a model (`[source.ocr.model]`). Formulas stay LaTeX: `$…$` inside a line of text, `$$…$$`
//! on their own. Page headers and footers, locations and pictures are left out; table cells (OTSL tokens) become
//! rows of `|`. Elements it does not know keep their text, so a new element loses its markup, not its words.

/// Elements left out with everything in them.
const DROP: &[&str] = &[
    "page_header",
    "page_footer",
    "location",
    "layer",
    "picture",
    "src",
    "href",
];
/// Elements that are blocks of their own (a blank line after them).
const BLOCKS: &[&str] = &[
    "text",
    "heading",
    "caption",
    "footnote",
    "code",
    "list",
    "table",
    "otsl",
    "chapter",
    "summary",
    "handwriting",
    "field_region",
    "cover",
    "index",
];
/// Table cell tokens (OTSL): each starts a cell.
const CELLS: &[&str] = &["fcel", "ecel", "lcel", "ucel", "xcel", "ched", "rhed", "corn", "srow"];

enum Tok<'a> {
    Open(&'a str, &'a str),
    Close(&'a str),
    Empty(&'a str),
    Text(String),
}

fn tokens(s: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let end = after.find("]]>").unwrap_or(after.len());
            out.push(Tok::Text(after[..end].to_string()));
            rest = after.get(end + 3..).unwrap_or("");
        } else if rest.starts_with('<') {
            let Some(end) = rest.find('>') else {
                out.push(Tok::Text(unescape(rest)));
                break;
            };
            let inner = &rest[1..end];
            rest = &rest[end + 1..];
            if let Some(name) = inner.strip_prefix('/') {
                out.push(Tok::Close(name.trim()));
            } else {
                let empty = inner.ends_with('/');
                let inner = inner.trim_end_matches('/').trim();
                let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
                out.push(if empty {
                    Tok::Empty(name)
                } else {
                    Tok::Open(name, attrs)
                });
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            out.push(Tok::Text(unescape(&rest[..end])));
            rest = &rest[end..];
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let at = attrs.find(&format!("{key}=\""))? + key.len() + 2;
    attrs[at..].split('"').next()
}

/// The page as Markdown.
pub fn to_markdown(doc: &str) -> String {
    let mut out = String::new();
    // open elements, innermost last
    let mut stack: Vec<&str> = Vec::new();
    let mut dropping = 0usize;
    let mut row_open = false;
    let block_end = |out: &mut String| {
        let t = out.trim_end_matches([' ', '\n']).len();
        out.truncate(t);
        if !out.is_empty() {
            out.push_str("\n\n");
        }
    };
    for tok in tokens(doc) {
        match tok {
            Tok::Open(name, attrs) => {
                if dropping > 0 || DROP.contains(&name) {
                    dropping += 1;
                    stack.push(name);
                    continue;
                }
                let in_text = stack
                    .iter()
                    .any(|e| BLOCKS.contains(e) && *e != "list" && *e != "table" && *e != "otsl");
                match name {
                    "heading" => {
                        block_end(&mut out);
                        let level = attr(attrs, "level").and_then(|l| l.parse::<usize>().ok()).unwrap_or(2);
                        out.push_str(&"#".repeat(level.clamp(1, 6)));
                        out.push(' ');
                    }
                    "formula" if in_text => out.push('$'),
                    "formula" => {
                        block_end(&mut out);
                        out.push_str("$$\n");
                    }
                    "code" => {
                        block_end(&mut out);
                        out.push_str("```\n");
                    }
                    "list_item" => out.push_str("- "),
                    n if BLOCKS.contains(&n) && !in_text => block_end(&mut out),
                    _ => {}
                }
                stack.push(name);
            }
            Tok::Close(name) => {
                // close up to the matching element (a model may leave one open)
                let Some(at) = stack.iter().rposition(|e| *e == name) else {
                    continue;
                };
                let closed: Vec<&str> = stack.drain(at..).collect();
                if dropping > 0 {
                    dropping = dropping.saturating_sub(closed.len());
                    continue;
                }
                let in_text = stack
                    .iter()
                    .any(|e| BLOCKS.contains(e) && *e != "list" && *e != "table" && *e != "otsl");
                match name {
                    "formula" if in_text => out.push('$'),
                    "formula" => {
                        out.push_str("\n$$");
                        block_end(&mut out);
                    }
                    "code" => {
                        out.push_str("\n```");
                        block_end(&mut out);
                    }
                    "table" | "otsl" => {
                        if row_open {
                            out.push_str(" |");
                            row_open = false;
                        }
                        block_end(&mut out);
                    }
                    "list_item" => out.push('\n'),
                    n if BLOCKS.contains(&n) && !in_text => block_end(&mut out),
                    _ => {}
                }
            }
            Tok::Empty(name) => {
                if dropping > 0 {
                    continue;
                }
                if CELLS.contains(&name) {
                    out.push_str(if row_open { " | " } else { "| " });
                    row_open = true;
                } else if name == "nl" && row_open {
                    out.push_str(" |\n");
                    row_open = false;
                } else if name == "br" || name == "nl" {
                    out.push('\n');
                } else if name == "page_break" {
                    block_end(&mut out);
                }
            }
            Tok::Text(t) => {
                if dropping == 0 {
                    out.push_str(&t);
                }
            }
        }
    }
    let t = out.trim_end().len();
    out.truncate(t);
    out.trim_start().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page() {
        let page = "<doclang><page_header><layer value=\"furniture\"/><location value=\"166\"/>SEMI-GROUPS</page_header>\
            <heading level=\"2\"><location value=\"60\"/>2.1.3 Robertson-Walker</heading>\
            <text><location value=\"18\"/>Then since <formula>\\mathbb{K}</formula> is a subgroup, \
            <formula>\\mathbb{K}\\supseteq[M]</formula> .</text>\
            <formula><location value=\"140\"/>ds^{2}=-c^{2}dt^{2}\\tag{2.18}</formula>\
            <text><![CDATA[We consider ]]><formula>M=\\{a\\}</formula> &amp; a &lt; b.</text>\
            <picture><location value=\"1\"/><caption>Figure 1</caption></picture></doclang>";
        assert_eq!(
            to_markdown(page),
            "## 2.1.3 Robertson-Walker\n\nThen since $\\mathbb{K}$ is a subgroup, $\\mathbb{K}\\supseteq[M]$ .\n\n\
             $$\nds^{2}=-c^{2}dt^{2}\\tag{2.18}\n$$\n\nWe consider $M=\\{a\\}$ & a < b."
        );
    }

    #[test]
    fn tables_lists_and_unclosed() {
        let t = "<doclang><table><otsl><ched/>x<ched/>y<nl/><fcel/>1<fcel/>2<nl/></otsl></table>\
            <list><list_item>one</list_item><list_item>two</list_item></list><text>cut off <formula>a+b";
        assert_eq!(to_markdown(t), "| x | y |\n| 1 | 2 |\n\n- one\n- two\n\ncut off $a+b");
        assert_eq!(to_markdown("plain words"), "plain words");
    }
}
