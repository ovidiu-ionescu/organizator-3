use std::collections::HashSet;

use ammonia::Builder;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd, TextMergeStream};
use pulldown_cmark_escape::{escape_href, escape_html};

#[derive(PartialEq)]
enum CustomBlocks {
    Code128,
    Code39,
    EAN13,
    None,
}

pub fn process_markdown(markdown: &str) -> String {
    process_markdown_with_origin(markdown, None)
}

pub fn process_markdown_with_origin(markdown: &str, origin: Option<&str>) -> String {
    // Set up options and parser. Strikethroughs are not part of the CommonMark standard
    // and we therefore must enable it explicitly.
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = TextMergeStream::new(Parser::new_ext(markdown, options));
    let mut in_custom_block = CustomBlocks::None;
    let transformed_stream = parser.map(|event| match event {
        Event::Start(Tag::Link {
            link_type: _,
            dest_url,
            title,
            id: _,
        }) => Event::Html(process_link(dest_url, title, origin)),
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(ref label))) => match label.as_ref() {
            "barcode128" => {
                in_custom_block = CustomBlocks::Code128;
                Event::Text("".into())
            }
            "barcode39" => {
                in_custom_block = CustomBlocks::Code39;
                Event::Text("".into())
            }
            "barcode13" => {
                in_custom_block = CustomBlocks::EAN13;
                Event::Text("".into())
            }
            _ => event,
        },
        Event::Text(text) if in_custom_block == CustomBlocks::Code128 => {
            //Event::Html(process_barcode128(text))
            Event::Html(process_barcode128_libre(text))
        }
        Event::Text(text) if in_custom_block == CustomBlocks::Code39 => {
            Event::Html(process_barcode39_libre(text))
        }
        Event::Text(text) if in_custom_block == CustomBlocks::EAN13 => {
            //Event::Html(process_barcode13(text))
            Event::Html(process_barcode13_libre(text))
        }
        Event::End(TagEnd::CodeBlock) if CustomBlocks::None != in_custom_block => {
            in_custom_block = CustomBlocks::None;
            Event::Text("".into()) // Consume the end tag
        }
        _ => event,
    });
    let mut html_output = String::new();
    pulldown_cmark::html::push_html(&mut html_output, transformed_stream);
    ammonia_clean(&html_output)
}

/// The byte offset of the `:` ending a URL scheme, when there is one.
///
/// This follows the URL syntax's scheme rule: an ASCII letter followed by letters, digits and
/// `+`, `-` or `.`. A relative path such as `memo/42` or `$$$filestore` has no scheme and so is
/// left to be resolved against the page's own address.
fn scheme_end(url: &str) -> Option<usize> {
    let mut chars = url.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    for (idx, c) in chars {
        if c == ':' {
            return Some(idx);
        }
        if !(c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
            return None;
        }
    }
    None
}

/// Whether a link points at something served by this app rather than at another site.
///
/// Relative links are always local. A URL with a scheme is local only when the browser's origin
/// was passed in and its scheme and host match it; `//host/path` is another site's protocol-
/// relative URL and stays external. Same-origin links, including the absolute memo URLs produced
/// by the copy-link button, then open in this tab, so the browser's back button returns to the
/// memo the reader came from instead of leaving a tab behind.
fn is_internal_link(url: &str, origin: Option<&str>) -> bool {
    if url.starts_with("//") {
        return false;
    }
    if scheme_end(url).is_none() {
        return true;
    }
    let Some(origin) = origin else {
        return false;
    };
    let origin = origin.trim_end_matches('/');
    if origin.is_empty() || url.len() < origin.len() || !url.is_char_boundary(origin.len()) {
        return false;
    }
    if !url[..origin.len()].eq_ignore_ascii_case(origin) {
        return false;
    }
    let rest = &url[origin.len()..];
    rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#')
}

fn process_link<'a>(dest_url: CowStr, title: CowStr, origin: Option<&str>) -> CowStr<'a> {
    let mut result = String::with_capacity(512);
    result.push_str("<a href=\"");
    if escape_href(&mut result, &dest_url).is_err() {
        return "".into();
    }
    if is_internal_link(&dest_url, origin) {
        result.push('"');
    } else {
        result.push_str("\" target=\"_blank\" rel=\"noopener noreferrer");
    }
    if !title.is_empty() {
        result.push_str("\" title=\"");
        if escape_html(&mut result, &title).is_err() {
            return "".into();
        }
    }
    result.push_str("\">");
    result.into()
}

fn process_barcode13_libre(text: CowStr) -> CowStr {
    format!(r#"<div data-gen="barcode13"><span>{}</span></div>"#, text).into()
}

fn process_barcode39_libre(text: CowStr) -> CowStr {
    format!(r#"<div data-gen="barcode39"><span>*{}*</span></div>"#, text).into()
}

fn process_barcode128_libre(text: CowStr) -> CowStr {
    let encoded = encode_libre_barcode_128(&text.trim());
    format!(r#"<div data-gen="barcode128"><span>{}</span></div>"#, encoded).into()
}

fn encode_libre_barcode_128(data: &str) -> String {
    let mut encoded = String::new();
    
    // 1. Start Character for Subset B is ASCII 204 (Ì)
    let start_char = 'Ì';
    encoded.push(start_char);

    let mut checksum: usize = 104; // Start value for Subset B

    for (i, c) in data.chars().enumerate() {
        let val = c as usize - 32;
        checksum += val * (i + 1);
        encoded.push(c);
    }

    // 2. Calculate Checksum Character
    let check_digit = (checksum % 103) as u8;
    
    // Map the check digit to the correct Libre Barcode character
    let check_char = match check_digit {
        0..=94 => (check_digit + 32) as char,
        _ => (check_digit + 100) as char, // Handles special shifts/stops
    };
    encoded.push(check_char);

    // 3. Stop Character is ASCII 206 (Î)
    encoded.push('Î');

    encoded
}

fn ammonia_clean(html: &str) -> String {
    let mut cleaner = Builder::default();

    // 1. Tags: Include containers and shapes
    let svg_tags: HashSet<&str> = [
        "svg",
        "g",
        "defs",
        "linearGradient",
        "stop",
        "circle",
        "ellipse",
        "line",
        "path",
        "polygon",
        "polyline",
        "rect",
        "symbol",
        "use",
    ]
    .iter()
    .cloned()
    .collect();

    // 2. Attributes: Include presentation and coordinates
    let svg_attrs: HashSet<&str> = [
        "viewBox",
        "xmlns",
        "d",
        "fill",
        "fill-opacity",
        "fill-rule",
        "stroke",
        "stroke-width",
        "stroke-linecap",
        "stroke-linejoin",
        "stroke-opacity",
        "cx",
        "cy",
        "r",
        "x",
        "y",
        "x1",
        "y1",
        "x2",
        "y2",
        "width",
        "height",
        "transform",
        "points",
        "offset",
        "stop-color",
        "style",
    ]
    .iter()
    .cloned()
    .collect();

    cleaner
        .add_tags(svg_tags)
        .add_generic_attributes(svg_attrs)
        // The rel attribute belongs only to links opened in another tab. Ammonia's default adds
        // noopener noreferrer to every link; disabling that lets the same-tab internal links keep
        // no rel, while process_link puts it on the external ones and the sanitizer allows it only
        // with that exact value.
        .link_rel(None)
        .add_tag_attribute_values("a", "rel", &["noopener noreferrer"])
        // Explicitly allow the 'id' attribute only on SVGs if you want to allow
        // internal referencing (e.g., gradients) - but be careful with ID collisions!
        .add_tag_attributes("g", &["id"])
        .add_tag_attributes("linearGradient", &["id"])
        .add_tag_attributes("path", &["id"])
        .add_tag_attributes("div", &["data-gen"])
        .add_tag_attribute_values("a", "target", &["_blank"])
        .add_tags(&["input"])
        .add_tag_attribute_values("input", "type", &["checkbox"])
        .add_tag_attribute_values("input", "checked", &[""])
        .add_tag_attribute_values("input", "disabled", &[""])
        ;
    cleaner.clean(html).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_markdown() {
        let markdown = r#"# Diabet

_2026-04-15_  

```
aha
```

```barcode128
ZD196821562
```
[microsoft](https://microsoft.com "aha")
<a href="https://example.com" target="forbidden" rel="noreferrer">Example Link</a>
_2024-01-17_  
Ochi [file](/files/72788a8d-1c70-462b-90b9-5d9527c0f4c6.pdf)

_2020-01-31T08:39:35+01:00_  
---
# Diabet

Dietist Wendy van Doorn\
info@annemariedietist.nl\
0620389055
    "#;
        let html = process_markdown(markdown);
        println!("{}", html);
        assert!(html.contains("<h1>Diabet</h1>"));
        // default to fonts
        //assert!(html.contains("svg"));
    }

    #[test]
    fn test_process_checkbox() {
        let markdown = r#"- [x] Task 1"#;
        let html = process_markdown(markdown);
        println!("{}", html);
        assert!(html.contains(r#"<input disabled="" type="checkbox" checked="""#));
    }

    #[test]
    fn test_internal_links_open_in_same_tab() {
        let origin = Some("https://organizator.ro");
        let internal_links = [
            "[memo](/memo/42)",
            "[memo](https://organizator.ro/memo/42)",
            "[file](/files/72788a8d-1c70-462b-90b9-5d9527c0f4c6.pdf)",
            "[synthetic]($$$filestore)",
            "[section](#part)",
        ];
        for markdown in internal_links {
            let html = process_markdown_with_origin(markdown, origin);
            assert!(
                !html.contains(r#"target="_blank""#),
                "expected {markdown} to stay in the same tab, got: {html}"
            );
            assert!(
                !html.contains(r#"noopener noreferrer"#) && !html.contains(r#"rel="#),
                "expected {markdown} to have no rel, got: {html}"
            );
        }

        let external = process_markdown_with_origin("[web](https://example.com/page)", origin);
        assert!(external.contains(r#"target="_blank""#));
        assert!(external.contains(r#"rel="noopener noreferrer""#));
        let other_site = process_markdown_with_origin(
            "[pillow](https://pillow.organizator.ro/memo/42)",
            origin,
        );
        assert!(other_site.contains(r#"target="_blank""#));
        assert!(other_site.contains(r#"rel="noopener noreferrer""#));
    }
}
