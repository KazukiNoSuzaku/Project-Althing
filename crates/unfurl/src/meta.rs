//! Reads a page's preview metadata: Open Graph, Twitter card and plain HTML
//! `<title>` / `<meta name="description">`.
//!
//! A small scanner rather than a full HTML parser: it only needs `<meta>`
//! tags and `<title>`, which live in `<head>`, and it must cope with
//! whatever a server returns (it never fails, it just finds less).

use std::collections::HashMap;

use url::Url;

/// What a page says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageMeta {
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    /// Absolute `http(s)` URL of the preview image.
    pub image: Option<Url>,
}

impl PageMeta {
    /// Worth showing a card for.
    #[must_use]
    pub fn is_useful(&self) -> bool {
        self.title.is_some() || self.description.is_some()
    }
}

const MAX_TITLE_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 300;
const MAX_SITE_CHARS: usize = 80;

/// Extracts [`PageMeta`] from `html`, resolving relative URLs against `base`
/// (the page's final URL, after redirects).
#[must_use]
pub fn parse(html: &str, base: &Url) -> PageMeta {
    let mut tags: HashMap<String, String> = HashMap::new();
    let mut title_tag: Option<String> = None;
    let lower = html.to_ascii_lowercase();

    let mut at = 0;
    while let Some(offset) = lower[at..].find('<') {
        let start = at + offset;
        let rest = &lower[start + 1..];
        if rest.starts_with("meta")
            && rest[4..].starts_with(|c: char| c.is_ascii_whitespace() || c == '/')
        {
            let (attributes, end) = read_attributes(html, start + 5);
            let key = attributes
                .get("property")
                .or_else(|| attributes.get("name"))
                .map(|k| k.trim().to_ascii_lowercase());
            if let (Some(key), Some(content)) = (key, attributes.get("content")) {
                tags.entry(key).or_insert_with(|| content.clone());
            }
            at = end;
        } else if rest.starts_with("title") && title_tag.is_none() {
            let Some(open_end) = lower[start..].find('>') else {
                break;
            };
            let text_start = start + open_end + 1;
            let text_end = lower[text_start..]
                .find("</title")
                .map_or(lower.len(), |i| text_start + i);
            title_tag = Some(html[text_start..text_end].to_owned());
            at = text_end;
        } else if rest.starts_with("body") {
            break; // metadata belongs in <head>
        } else if rest.starts_with("!--") {
            at = lower[start..]
                .find("-->")
                .map_or(lower.len(), |i| start + i + 3);
        } else if rest.starts_with("script") || rest.starts_with("style") {
            let close = if rest.starts_with("script") {
                "</script"
            } else {
                "</style"
            };
            at = lower[start + 1..]
                .find(close)
                .map_or(lower.len(), |i| start + 1 + i);
        } else {
            at = start + 1;
        }
    }

    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| tags.get(*key))
            .map(String::as_str)
    };
    let title = pick(&["og:title", "twitter:title"])
        .map(str::to_owned)
        .or(title_tag);
    let description = pick(&["og:description", "twitter:description", "description"]);
    let site_name = pick(&["og:site_name", "application-name"]);
    let image = pick(&[
        "og:image:secure_url",
        "og:image",
        "og:image:url",
        "twitter:image",
        "twitter:image:src",
    ])
    .and_then(|src| base.join(decode_entities(src).trim()).ok())
    .filter(|url| matches!(url.scheme(), "http" | "https"));

    PageMeta {
        title: title.and_then(|t| clean(&t, MAX_TITLE_CHARS)),
        description: description.and_then(|d| clean(d, MAX_DESCRIPTION_CHARS)),
        site_name: site_name.and_then(|s| clean(s, MAX_SITE_CHARS)),
        image,
    }
}

/// Attributes of the tag whose name ends at `from`, and where the tag ends.
fn read_attributes(html: &str, from: usize) -> (HashMap<String, String>, usize) {
    let bytes = html.as_bytes();
    let mut attributes = HashMap::new();
    let mut i = from;
    loop {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' {
            return (attributes, (i + 1).min(bytes.len()));
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'>' | b'/')
        {
            i += 1;
        }
        let name = html[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                let value_start = i + 1;
                let value_end = bytes[value_start..]
                    .iter()
                    .position(|&b| b == quote)
                    .map_or(bytes.len(), |p| value_start + p);
                value = html[value_start..value_end].to_owned();
                i = (value_end + 1).min(bytes.len());
            } else {
                let value_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                value = html[value_start..i].to_owned();
            }
        }
        if !name.is_empty() {
            attributes.entry(name).or_insert(value);
        }
    }
}

/// Entities decoded, whitespace collapsed, cut to `max` characters.
fn clean(text: &str, max: usize) -> Option<String> {
    let decoded = decode_entities(text);
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() <= max {
        return Some(collapsed);
    }
    let cut: String = collapsed.chars().take(max - 1).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// Character references: the named ones pages actually use in titles,
/// and every numeric one.
fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest[1..]
            .find(';')
            .filter(|&end| end <= 10)
            .and_then(|end| {
                let entity = &rest[1..=end];
                let c = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    "rsquo" => Some('’'),
                    "lsquo" => Some('‘'),
                    "rdquo" => Some('”'),
                    "ldquo" => Some('“'),
                    _ => entity.strip_prefix('#').and_then(|number| {
                        let code = match number.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok(),
                            None => number.parse().ok(),
                        };
                        code.and_then(char::from_u32)
                    }),
                };
                c.map(|c| (c, end + 2))
            });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://example.com/blog/post").expect("url")
    }

    #[test]
    fn reads_open_graph() {
        let html = r#"<!doctype html><html><head>
            <title>Fallback title</title>
            <meta property="og:title" content="The Real Title &amp; More">
            <META PROPERTY='og:description' CONTENT='A  short
                description.'>
            <meta property="og:site_name" content="Example">
            <meta property="og:image" content="/images/card.png" />
        </head><body><meta property="og:title" content="ignored"></body></html>"#;
        let meta = parse(html, &base());
        assert_eq!(meta.title.as_deref(), Some("The Real Title & More"));
        assert_eq!(meta.description.as_deref(), Some("A short description."));
        assert_eq!(meta.site_name.as_deref(), Some("Example"));
        assert_eq!(
            meta.image.as_ref().map(Url::as_str),
            Some("https://example.com/images/card.png")
        );
        assert!(meta.is_useful());
    }

    #[test]
    fn falls_back_to_twitter_and_plain_html() {
        let html = r#"<head><title> Plain &#8211; Title </title>
            <meta name="description" content="Plain description">
            <meta name="twitter:image" content="https://cdn.example.com/x.jpg?a=1&amp;b=2">"#;
        let meta = parse(html, &base());
        assert_eq!(meta.title.as_deref(), Some("Plain – Title"));
        assert_eq!(meta.description.as_deref(), Some("Plain description"));
        assert_eq!(meta.site_name, None);
        assert_eq!(
            meta.image.as_ref().map(Url::as_str),
            Some("https://cdn.example.com/x.jpg?a=1&b=2")
        );
    }

    #[test]
    fn ignores_comments_scripts_and_odd_schemes() {
        let html = r#"<head>
            <!-- <meta property="og:title" content="commented out"> -->
            <script>var s = '<meta property="og:title" content="in a script">';</script>
            <meta property="og:title" content=Unquoted>
            <meta property="og:image" content="javascript:alert(1)">
        </head>"#;
        let meta = parse(html, &base());
        assert_eq!(meta.title.as_deref(), Some("Unquoted"));
        assert_eq!(meta.image, None);
    }

    #[test]
    fn copes_with_broken_html_and_long_text() {
        assert_eq!(parse("", &base()), PageMeta::default());
        assert_eq!(
            parse(
                "<meta property=\"og:title\" content=\"unterminated",
                &base()
            )
            .title
            .as_deref(),
            Some("unterminated")
        );
        assert!(!parse("<title></title>", &base()).is_useful());
        let long = format!(
            r#"<meta property="og:title" content="{}">"#,
            "word ".repeat(100)
        );
        let title = parse(&long, &base()).title.expect("title");
        assert!(title.chars().count() <= MAX_TITLE_CHARS);
        assert!(title.ends_with('…'));
        assert_eq!(
            decode_entities("a &bogus; b &#x1F600; c & d"),
            "a &bogus; b 😀 c & d"
        );
    }
}
