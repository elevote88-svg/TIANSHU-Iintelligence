//! 抓取（HTTP＋重試）、解析（RSS/Atom/API）、轉為 `Doc`。

use crate::config::SourceConfig;
use crate::feed::{self, RawItem, collapse_ws, decode_entities, strip_html, truncate_chars};
use crate::store::Doc;
use crate::util::{iso_from_unix, normalize_date};
use sha2::{Digest, Sha256};
use std::time::Duration;

pub const ACCEPT: &str = "application/rss+xml, application/atom+xml, application/xml, text/xml, application/json;q=0.9, */*;q=0.5";
pub const RETRY_DELAYS_MS: [u64; 3] = [1000, 2000, 4000];

#[derive(Debug, Clone)]
pub struct SourceOutcome {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub fetched: usize,
    pub docs: Vec<Doc>,
    pub error: Option<String>,
}

pub fn sha256_hex(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    hex::encode(h.finalize())
}

pub fn content_hash(title: &str, summary: &str, content: &str) -> String {
    sha256_hex(&format!("{title}\n{summary}\n{content}"))
}

pub fn idempotency_key(source: &str, url: &str, content_hash: &str) -> String {
    sha256_hex(&format!("{source}\n{url}\n{content_hash}"))
}

fn clean(s: &str) -> String {
    let once = decode_entities(s);
    let stripped = strip_html(&once);
    strip_html(&stripped)
}

/// 把原始條目轉成 `source_docs` 文件。
pub fn make_doc(src: &SourceConfig, item: &RawItem, fetched_at: &str) -> Option<Doc> {
    let title = truncate_chars(&collapse_ws(&item.title), 500);
    let url = item.link.trim().to_string();
    if title.is_empty() || url.is_empty() {
        return None;
    }
    let summary = truncate_chars(&collapse_ws(&item.summary), 1000);
    let content = truncate_chars(&item.content, 20_000);
    let ch = content_hash(&title, &summary, &content);
    let source = src.source_category();
    let key = idempotency_key(source, &url, &ch);
    let id = format!("src_{}", &key[..16]);
    Some(Doc {
        id,
        source: source.to_string(),
        source_name: src.id.clone(),
        url,
        title,
        summary,
        content,
        published_at: normalize_date(&item.published_at),
        fetched_at: fetched_at.to_string(),
        content_hash: ch,
        idempotency_key: key,
        lang: src.lang().to_string(),
        status: "new".to_string(),
    })
}

/// 鉅亨網 API（`items.data[]`）。
pub fn parse_cnyes(body: &str) -> Result<Vec<RawItem>, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("JSON 解析失敗：{e}"))?;
    let arr = v
        .pointer("/items/data")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "找不到 items.data".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for it in arr {
        let news_id = match it.get("newsId") {
            Some(serde_json::Value::Number(n)) => n.to_string(),
            Some(serde_json::Value::String(s)) => s.clone(),
            _ => String::new(),
        };
        let title = clean(it.get("title").and_then(|x| x.as_str()).unwrap_or(""));
        let content = clean(it.get("content").and_then(|x| x.as_str()).unwrap_or(""));
        let summary = clean(it.get("summary").and_then(|x| x.as_str()).unwrap_or(""));
        let publish = it.get("publishAt").and_then(|x| x.as_i64()).unwrap_or(0);
        if news_id.is_empty() || title.is_empty() {
            continue;
        }
        out.push(RawItem {
            title,
            link: format!("https://news.cnyes.com/news/id/{news_id}"),
            summary,
            content,
            published_at: if publish > 0 {
                iso_from_unix(publish)
            } else {
                String::new()
            },
            guid: news_id,
            video_id: String::new(),
        });
    }
    Ok(out)
}

/// 抓文字（5xx／429 退避重試；404 等不重試）。
pub async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let mut retry = 0usize;
    loop {
        match client.get(url).header("Accept", ACCEPT).send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return resp.text().await.map_err(|e| format!("讀取回應失敗：{e}"));
                }
                let code = status.as_u16();
                let retryable = code == 429 || code >= 500;
                if retryable && retry < RETRY_DELAYS_MS.len() {
                    tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[retry])).await;
                    retry += 1;
                    continue;
                }
                return Err(format!("HTTP {code}"));
            }
            Err(e) => {
                if retry < RETRY_DELAYS_MS.len() {
                    tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[retry])).await;
                    retry += 1;
                    continue;
                }
                return Err(format!("連線失敗：{e}"));
            }
        }
    }
}

/// 抓單一來源並轉成文件。
pub async fn collect_source(
    client: &reqwest::Client,
    src: &SourceConfig,
    fetched_at: &str,
    limit: usize,
) -> SourceOutcome {
    let res: Result<Vec<RawItem>, String> = async {
        let url = src.resolved_url()?;
        let body = fetch_text(client, &url).await?;
        if src.kind == "api" {
            parse_cnyes(&body)
        } else {
            feed::parse_feed(&body)
        }
    }
    .await;
    match res {
        Ok(items) => {
            let fetched = items.len();
            let docs: Vec<Doc> = items
                .iter()
                .take(limit)
                .filter_map(|it| make_doc(src, it, fetched_at))
                .collect();
            SourceOutcome {
                id: src.id.clone(),
                name: src.name.clone(),
                ok: true,
                fetched,
                docs,
                error: None,
            }
        }
        Err(e) => SourceOutcome {
            id: src.id.clone(),
            name: src.name.clone(),
            ok: false,
            fetched: 0,
            docs: Vec::new(),
            error: Some(e),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src() -> SourceConfig {
        SourceConfig {
            id: "cnyes".into(),
            name: "鉅亨網".into(),
            kind: "rss".into(),
            url: Some("https://feeds.feedburner.com/cnyes".into()),
            query: None,
            channel_id: None,
            board: None,
            enabled: Some(true),
            weight: None,
            lang: None,
            note: None,
        }
    }

    #[test]
    fn makes_doc_with_stable_hashes() {
        let item = RawItem {
            title: "台積電 法說".into(),
            link: "https://example.com/1".into(),
            summary: "摘要".into(),
            content: "內容".into(),
            published_at: "Tue, 23 Dec 2026 07:00:00 +0800".into(),
            guid: "1".into(),
            video_id: String::new(),
        };
        let d1 = make_doc(&src(), &item, "2026-12-23T00:00:00Z").unwrap();
        let d2 = make_doc(&src(), &item, "2026-12-23T01:00:00Z").unwrap();
        assert_eq!(d1.idempotency_key, d2.idempotency_key);
        assert_eq!(d1.id, d2.id);
        assert!(d1.id.starts_with("src_"));
        assert_eq!(d1.id.len(), 20);
        assert_eq!(d1.source, "news_rss");
        assert_eq!(d1.source_name, "cnyes");
        assert_eq!(d1.published_at, "2026-12-23T07:00:00+08:00");
        assert_eq!(d1.status, "new");
        // 內容不同 → 不同 key
        let mut item2 = item.clone();
        item2.content = "內容改了".into();
        let d3 = make_doc(&src(), &item2, "2026-12-23T00:00:00Z").unwrap();
        assert_ne!(d1.idempotency_key, d3.idempotency_key);
    }

    #[test]
    fn skips_items_without_title_or_link() {
        let item = RawItem {
            link: "https://example.com/1".into(),
            ..Default::default()
        };
        assert!(make_doc(&src(), &item, "t").is_none());
        let item = RawItem {
            title: "只有標題".into(),
            ..Default::default()
        };
        assert!(make_doc(&src(), &item, "t").is_none());
        let item = RawItem {
            title: "x".into(),
            link: "ftp://bad".into(),
            ..Default::default()
        };
        // make_doc 不檢 link 協定（feed 解析已檢）；仍可產生
        assert!(make_doc(&src(), &item, "t").is_some());
    }

    #[test]
    fn parses_cnyes_json() {
        let body = r#"{"items":{"total":1,"data":[
          {"newsId":6702636,"title":"台股收盤 &amp; 法說","content":"&lt;p&gt;第一段&lt;/p&gt;","summary":"摘要","publishAt":1798009475}
        ]}}"#;
        let items = parse_cnyes(body).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].link, "https://news.cnyes.com/news/id/6702636");
        assert_eq!(items[0].title, "台股收盤 & 法說");
        assert_eq!(items[0].content, "第一段");
        assert!(items[0].published_at.starts_with("2026-"));
        assert!(parse_cnyes("{}").is_err());
        assert!(parse_cnyes("not json").is_err());
    }
}
