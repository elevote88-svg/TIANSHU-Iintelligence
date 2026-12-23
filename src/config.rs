//! 來源設定（`sources.json`）。

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SourcesConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub note: String,
    pub sources: Vec<SourceConfig>,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SourceConfig {
    pub id: String,
    pub name: String,
    /// rss / google_news / youtube_rss / ptt_atom / api / telegram / threads / dcard / forum / podcast / official / manual
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl SourceConfig {
    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    pub fn lang(&self) -> &str {
        self.lang.as_deref().unwrap_or("zh-TW")
    }

    /// `source_docs.source` 分類。
    pub fn source_category(&self) -> &'static str {
        match self.kind.as_str() {
            "rss" => "news_rss",
            "google_news" => "google_news",
            "youtube_rss" => "youtube_news",
            "ptt_atom" => "ptt",
            "api" => "api",
            "telegram" => "telegram",
            "threads" => "threads",
            "dcard" => "dcard",
            "forum" => "forum",
            "podcast" => "podcast",
            "official" => "official",
            "manual" => "manual",
            _ => "news_web",
        }
    }

    /// 實際抓取 URL。
    pub fn resolved_url(&self) -> Result<String, String> {
        match self.kind.as_str() {
            "google_news" => {
                if let Some(q) = self.query.as_deref() {
                    let q = q.trim();
                    if q.is_empty() {
                        return Err("google_news 缺 query".into());
                    }
                    Ok(format!(
                        "https://news.google.com/rss/search?q={}&hl=zh-TW&gl=TW&ceid=TW:zh-Hant",
                        percent_encode(q)
                    ))
                } else if let Some(u) = self.url.as_deref() {
                    Ok(u.trim().to_string())
                } else {
                    Err("google_news 缺 url 或 query".into())
                }
            }
            "youtube_rss" => {
                if let Some(cid) = self.channel_id.as_deref() {
                    let cid = cid.trim();
                    if cid.is_empty() {
                        return Err("youtube_rss 缺 channel_id".into());
                    }
                    Ok(format!(
                        "https://www.youtube.com/feeds/videos.xml?channel_id={cid}"
                    ))
                } else if let Some(u) = self.url.as_deref() {
                    Ok(u.trim().to_string())
                } else {
                    Err("youtube_rss 缺 channel_id 或 url".into())
                }
            }
            "ptt_atom" => {
                if let Some(u) = self.url.as_deref() {
                    Ok(u.trim().to_string())
                } else if let Some(b) = self.board.as_deref() {
                    let b = b.trim();
                    if b.is_empty() {
                        return Err("ptt_atom 缺 board".into());
                    }
                    Ok(format!("https://www.ptt.cc/atom/{b}.xml"))
                } else {
                    Err("ptt_atom 缺 url 或 board".into())
                }
            }
            _ => match self.url.as_deref() {
                Some(u) if !u.trim().is_empty() => Ok(u.trim().to_string()),
                _ => Err(format!("來源 {} 缺 url", self.id)),
            },
        }
    }
}

/// RFC 3986 unreserved 以外的字元做 UTF-8 百分比編碼。
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        let c = *b;
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~') {
            out.push(c as char);
        } else {
            out.push('%');
            out.push_str(&format!("{c:02X}"));
        }
    }
    out
}

pub fn load(path: &Path) -> Result<SourcesConfig, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("讀不到設定檔 {}：{e}", path.display()))?;
    let cfg: SourcesConfig =
        serde_json::from_str(&text).map_err(|e| format!("設定檔 JSON 解析失敗：{e}"))?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(kind: &str, url: Option<&str>) -> SourceConfig {
        SourceConfig {
            id: "t".into(),
            name: "測試".into(),
            kind: kind.into(),
            url: url.map(|s| s.to_string()),
            query: None,
            channel_id: None,
            board: None,
            enabled: None,
            weight: None,
            lang: None,
            note: None,
        }
    }

    #[test]
    fn resolves_urls_by_type() {
        let mut g = src("google_news", None);
        g.query = Some("site:ctee.com.tw".into());
        assert_eq!(
            g.resolved_url().unwrap(),
            "https://news.google.com/rss/search?q=site%3Actee.com.tw&hl=zh-TW&gl=TW&ceid=TW:zh-Hant"
        );
        let mut y = src("youtube_rss", None);
        y.channel_id = Some("UC5nwNW4KdC0SzrhF9BXEYOQ".into());
        assert!(
            y.resolved_url()
                .unwrap()
                .contains("channel_id=UC5nwNW4KdC0SzrhF9BXEYOQ")
        );
        let mut p = src("ptt_atom", None);
        p.board = Some("Stock".into());
        assert_eq!(
            p.resolved_url().unwrap(),
            "https://www.ptt.cc/atom/Stock.xml"
        );
        assert_eq!(
            src("rss", Some("https://x.test/feed"))
                .resolved_url()
                .unwrap(),
            "https://x.test/feed"
        );
        assert!(src("rss", None).resolved_url().is_err());
    }

    #[test]
    fn categories_and_defaults() {
        assert_eq!(src("rss", None).source_category(), "news_rss");
        assert_eq!(src("youtube_rss", None).source_category(), "youtube_news");
        assert_eq!(src("ptt_atom", None).source_category(), "ptt");
        assert!(src("rss", None).enabled());
        assert_eq!(src("rss", None).lang(), "zh-TW");
    }

    #[test]
    fn encodes_utf8() {
        assert_eq!(percent_encode("台積電"), "%E5%8F%B0%E7%A9%8D%E9%9B%BB");
        assert_eq!(percent_encode("a-b_c.d~e"), "a-b_c.d~e");
    }
}
