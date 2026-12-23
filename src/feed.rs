//! 最小 RSS／Atom／RDF 解析器（不引外部 XML crate）。
//!
//! 切 token（標籤／文字／CDATA／註解／PI／DOCTYPE，引號內 `>` 略過），
//! 解 5 個 XML 實體與數字實體，再以狀態機抽 `item`／`entry` 欄位。
//! 支援：RSS 2.0、Atom、RDF（RSS 1.0）、Google News RSS、YouTube Atom、PTT Atom。

use serde::{Deserialize, Serialize};

/// 一則原始條目（尚未正規化）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawItem {
    pub title: String,
    pub link: String,
    pub summary: String,
    pub content: String,
    pub published_at: String,
    pub guid: String,
    pub video_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        empty: bool,
    },
    End {
        name: String,
    },
    Text(String),
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(semi) = after.find(';') else {
            out.push_str(after);
            return out;
        };
        let ent = &after[1..semi];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_attrs(rest: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = rest[name_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            if !name.is_empty() {
                attrs.push((name, String::new()));
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let q = bytes[i];
        if q == b'"' || q == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let val = decode_entities(&rest[val_start..i.min(rest.len())]);
            attrs.push((name, val));
            if i < bytes.len() {
                i += 1;
            }
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let val = decode_entities(&rest[val_start..i]);
            attrs.push((name, val));
        }
    }
    attrs
}

fn tokenize(xml: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if i > text_start {
            tokens.push(Token::Text(decode_entities(&xml[text_start..i])));
        }
        let rest = &xml[i..];
        if rest.starts_with("<!--") {
            match xml[i + 4..].find("-->") {
                Some(p) => i = i + 4 + p + 3,
                None => break,
            }
            text_start = i;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            match xml[i + 9..].find("]]>") {
                Some(p) => {
                    tokens.push(Token::Text(xml[i + 9..i + 9 + p].to_string()));
                    i = i + 9 + p + 3;
                }
                None => break,
            }
            text_start = i;
            continue;
        }
        if rest.starts_with("<?") {
            match xml[i + 2..].find("?>") {
                Some(p) => i = i + 2 + p + 2,
                None => break,
            }
            text_start = i;
            continue;
        }
        if rest.starts_with("<!") {
            match find_tag_end(xml, i) {
                Some(end) => i = end + 1,
                None => break,
            }
            text_start = i;
            continue;
        }
        let Some(end) = find_tag_end(xml, i) else {
            break;
        };
        let inner = &xml[i + 1..end];
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim();
            if !name.is_empty() {
                tokens.push(Token::End {
                    name: name.to_string(),
                });
            }
        } else {
            let empty = inner.ends_with('/');
            let body = if empty {
                &inner[..inner.len() - 1]
            } else {
                inner
            };
            let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
            let name = body[..name_end].to_string();
            if !name.is_empty() {
                let attrs = parse_attrs(&body[name_end..]);
                tokens.push(Token::Start { name, attrs, empty });
            }
        }
        i = end + 1;
        text_start = i;
    }
    if text_start < xml.len() {
        let tail = &xml[text_start..];
        if !tail.trim().is_empty() {
            tokens.push(Token::Text(decode_entities(tail)));
        }
    }
    tokens
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// 去掉 HTML 標籤並壓縮空白（`<` 後不是字母／`/`／`!`／`?` 時視為普通字元）。
pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                out.push(' ');
            }
            continue;
        }
        if ch == '<' {
            match chars.peek() {
                Some(c) if c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?') => {
                    in_tag = true;
                    continue;
                }
                _ => {
                    out.push('<');
                    continue;
                }
            }
        }
        out.push(ch);
    }
    collapse_ws(&out)
}

pub fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !last_ws && !out.is_empty() {
                out.push(' ');
            }
            last_ws = true;
        } else {
            out.push(ch);
            last_ws = false;
        }
    }
    out.trim().to_string()
}

fn clean_text(raw: &str) -> String {
    let once = decode_entities(raw);
    let stripped = strip_html(&once);
    strip_html(&stripped)
}

#[derive(Default)]
struct Pending {
    description: String,
    content_encoded: String,
    media_description: String,
    summary: String,
    pub_date: String,
    published: String,
    updated: String,
    dc_date: String,
    title: String,
    link: String,
    guid: String,
    video_id: String,
}

impl Pending {
    fn finish(self) -> Option<RawItem> {
        let title = clean_text(&self.title);
        let mut link = self.link.trim().to_string();
        let video_id = self.video_id.trim().to_string();
        if link.is_empty() && !video_id.is_empty() {
            link = format!("https://www.youtube.com/watch?v={video_id}");
        }
        if link.is_empty() || title.is_empty() {
            return None;
        }
        if !link.starts_with("http://") && !link.starts_with("https://") {
            return None;
        }
        let content_raw = first_non_empty(&[
            &self.content_encoded,
            &self.description,
            &self.media_description,
            &self.summary,
        ]);
        let summary_raw =
            first_non_empty(&[&self.summary, &self.description, &self.media_description]);
        let content = clean_text(&content_raw);
        let summary = clean_text(&summary_raw);
        let published_at = first_non_empty(&[
            &self.published,
            &self.pub_date,
            &self.dc_date,
            &self.updated,
        ]);
        let guid = self.guid.trim().to_string();
        Some(RawItem {
            title,
            link,
            summary,
            content,
            published_at,
            guid,
            video_id,
        })
    }
}

fn first_non_empty(list: &[&String]) -> String {
    for s in list {
        if !s.trim().is_empty() {
            return (*s).clone();
        }
    }
    String::new()
}

/// 解析 RSS／Atom／RDF。
pub fn parse_feed(xml: &str) -> Result<Vec<RawItem>, String> {
    let head: String = xml.chars().take(4000).collect::<String>().to_lowercase();
    if !(head.contains("<rss") || head.contains("<rdf") || head.contains("<feed")) {
        return Err("不是 RSS/Atom/RDF feed".to_string());
    }
    let tokens = tokenize(xml);
    let mut items = Vec::new();
    let mut cur: Option<Pending> = None;
    let mut capture: Option<String> = None;
    for tok in tokens {
        match tok {
            Token::Start { name, attrs, empty } => {
                let lname = name.to_ascii_lowercase();
                if lname == "item" || lname == "entry" {
                    cur = Some(Pending::default());
                    capture = None;
                    continue;
                }
                if cur.is_none() {
                    continue;
                }
                match lname.as_str() {
                    "link" => {
                        if let Some(href) = attr(&attrs, "href") {
                            let rel = attr(&attrs, "rel");
                            let p = cur.as_mut().expect("checked");
                            if (rel.is_none() || rel == Some("alternate")) && p.link.is_empty() {
                                p.link = href.to_string();
                            }
                        } else if !empty {
                            capture = Some("link".into());
                        }
                    }
                    "title" | "description" | "summary" | "content" | "content:encoded"
                    | "pubdate" | "published" | "updated" | "dc:date" | "guid" | "id"
                    | "yt:videoid" | "media:description"
                        if !empty =>
                    {
                        capture = Some(lname);
                    }
                    _ => {}
                }
            }
            Token::Text(text) => {
                let (Some(p), Some(tag)) = (cur.as_mut(), capture.as_deref()) else {
                    continue;
                };
                match tag {
                    "title" => p.title.push_str(&text),
                    "link" => p.link.push_str(text.trim()),
                    "description" => p.description.push_str(&text),
                    "summary" => p.summary.push_str(&text),
                    "content" => p.summary.push_str(&text),
                    "content:encoded" => p.content_encoded.push_str(&text),
                    "pubdate" => p.pub_date.push_str(text.trim()),
                    "published" => p.published.push_str(text.trim()),
                    "updated" => p.updated.push_str(text.trim()),
                    "dc:date" => p.dc_date.push_str(text.trim()),
                    "guid" => p.guid.push_str(text.trim()),
                    "id" => {
                        if p.guid.is_empty() {
                            p.guid.push_str(text.trim());
                        }
                    }
                    "yt:videoid" => p.video_id.push_str(text.trim()),
                    "media:description" => p.media_description.push_str(&text),
                    _ => {}
                }
            }
            Token::End { name } => {
                let lname = name.to_ascii_lowercase();
                if lname == "item" || lname == "entry" {
                    if let Some(p) = cur.take()
                        && let Some(item) = p.finish()
                    {
                        items.push(item);
                    }
                    capture = None;
                } else if capture.as_deref() == Some(lname.as_str()) {
                    capture = None;
                }
            }
        }
    }
    Ok(items)
}

/// 抓取用的原始條目上限（避免單一來源異常肥大）。
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    s.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/">
<channel><title>測試</title>
<item>
  <title>台積電 &amp; 供應鏈</title>
  <link>https://example.com/a</link>
  <description><![CDATA[<p>第一段 <b>粗體</b></p>]]></description>
  <pubDate>Tue, 23 Dec 2026 07:00:00 +0800</pubDate>
  <guid>g-1</guid>
</item>
<item>
  <title>只有標題</title>
  <description>沒有連結應被略過</description>
</item>
</channel></rss>"#;

    const ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:media="http://search.yahoo.com/mrss/">
<title>頻道</title>
<entry>
  <id>yt:video:abc</id>
  <yt:videoId>abc</yt:videoId>
  <title>影片標題</title>
  <link rel="alternate" href="https://www.youtube.com/watch?v=abc"/>
  <published>2026-12-23T02:02:54+00:00</published>
  <media:group><media:description>描述 &lt;b&gt;x&lt;/b&gt;</media:description></media:group>
</entry>
</feed>"#;

    const RDF: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel><title>Nikkei</title></channel>
<item rdf:about="https://asia.nikkei.com/x">
  <title>Asia story</title>
  <link>https://asia.nikkei.com/x</link>
  <description>Desc</description>
  <dc:date>2026-12-23T01:00:00+09:00</dc:date>
</item>
</rdf:RDF>"#;

    const GNEWS: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Google News</title>
<item>
  <title>台股重挫 - 工商時報</title>
  <link>https://news.google.com/rss/articles/CBMi123</link>
  <guid isPermaLink="false">CBMi123</guid>
  <pubDate>Mon, 22 Dec 2026 23:30:00 GMT</pubDate>
  <description>&lt;a href="https://news.google.com/rss/articles/CBMi123"&gt;台股重挫&lt;/a&gt;&amp;nbsp;&amp;nbsp;&lt;font color="#6f6f6f"&gt;工商時報&lt;/font&gt;</description>
  <source url="https://ctee.com.tw">工商時報</source>
</item>
</channel></rss>"##;

    #[test]
    fn parses_rss_items() {
        let items = parse_feed(RSS).unwrap();
        assert_eq!(items.len(), 1);
        let it = &items[0];
        assert_eq!(it.title, "台積電 & 供應鏈");
        assert_eq!(it.link, "https://example.com/a");
        assert_eq!(it.content, "第一段 粗體");
        assert_eq!(it.published_at, "Tue, 23 Dec 2026 07:00:00 +0800");
        assert_eq!(it.guid, "g-1");
    }

    #[test]
    fn parses_atom_youtube_entry() {
        let items = parse_feed(ATOM).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].video_id, "abc");
        assert_eq!(items[0].link, "https://www.youtube.com/watch?v=abc");
        assert_eq!(items[0].content, "描述 x");
        assert_eq!(items[0].published_at, "2026-12-23T02:02:54+00:00");
    }

    #[test]
    fn parses_rdf_item() {
        let items = parse_feed(RDF).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Asia story");
        assert_eq!(items[0].published_at, "2026-12-23T01:00:00+09:00");
    }

    #[test]
    fn parses_google_news_item() {
        let items = parse_feed(GNEWS).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "台股重挫 - 工商時報");
        assert_eq!(items[0].content, "台股重挫 工商時報");
        assert_eq!(items[0].published_at, "Mon, 22 Dec 2026 23:30:00 GMT");
    }

    #[test]
    fn rejects_html() {
        assert!(parse_feed("<html><body>hi</body></html>").is_err());
        assert!(parse_feed("not xml").is_err());
    }

    #[test]
    fn strips_html_and_collapses() {
        assert_eq!(strip_html("<p>a</p>\n\n<p>b</p>"), "a b");
        assert_eq!(strip_html("1 < 2"), "1 < 2");
        assert_eq!(truncate_chars("台積電", 2), "台積");
    }
}
