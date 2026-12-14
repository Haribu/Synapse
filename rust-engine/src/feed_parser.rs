use crate::cleaner::{clean_url, decode_html_entities, strip_inline_css_and_scripts};
use crate::ssrf::resolve_and_validate_url;
use chrono::DateTime;
use once_cell::sync::Lazy;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use regex::Regex;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};

static RE_HTML_TAGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<[^>]+>").unwrap());
static RE_YT_VIDEO: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?:youtube\.com/watch\?v=|youtu\.be/|youtube\.com/embed/)([a-zA-Z0-9_-]{11})")
        .unwrap()
});
static SEL_ALT_FEED: Lazy<Selector> =
    Lazy::new(|| Selector::parse(r#"link[rel~="alternate"][href], link[type*="rss"][href], link[type*="atom"][href]"#).unwrap());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedItem {
    pub guid: String,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub snippet: Option<String>,
    pub content: Option<String>,
    pub published_at: Option<i64>,
    pub media_type: String,
    pub video_id: Option<String>,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedFeedResult {
    pub title: String,
    pub site_url: Option<String>,
    pub description: Option<String>,
    pub items: Vec<ParsedItem>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub discovered_feed_url: Option<String>,
}

/// Implements Synapse BACKLOG Item #2: structured status classification for HTTP 304, 402/403 paywalls, and 429 backoff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedFetchOutcome {
    Ok(ParsedFeedResult),
    NotModified,
    PaywalledOrRestricted {
        http_status: u16,
        reason: String,
    },
    RateLimited {
        retry_after_ms: u64,
    },
    DiscoveredAlternateFeed {
        feed_url: String,
    },
    Error(String),
}

pub fn classify_http_feed_response(
    status: u16,
    body: &[u8],
    base_url: &str,
    retry_after_header: Option<&str>,
    etag: Option<String>,
    last_modified: Option<String>,
    attempt: u32,
) -> FeedFetchOutcome {
    match status {
        304 => FeedFetchOutcome::NotModified,
        402 | 403 => FeedFetchOutcome::PaywalledOrRestricted {
            http_status: status,
            reason: if status == 402 {
                "HTTP 402 Payment Required (paywalled feed/origin)".to_string()
            } else {
                "HTTP 403 Forbidden (access-restricted origin; skipping blind retry)".to_string()
            },
        },
        429 => FeedFetchOutcome::RateLimited {
            retry_after_ms: compute_rate_limit_backoff_ms(attempt, retry_after_header, status as u64),
        },
        200..=299 => {
            if let Ok(mut parsed) = parse_feed_bytes(body, Some(base_url)) {
                if !parsed.items.is_empty() || !parsed.title.is_empty() {
                    parsed.etag = etag;
                    parsed.last_modified = last_modified;
                    return FeedFetchOutcome::Ok(parsed);
                }
            }
            let as_str = String::from_utf8_lossy(body);
            if let Some(feed_url) = discover_feed_url_from_html(&as_str, base_url) {
                return FeedFetchOutcome::DiscoveredAlternateFeed { feed_url };
            }
            FeedFetchOutcome::Error("Response was neither valid RSS/Atom/JSON Feed nor HTML with a feed link".to_string())
        }
        other => FeedFetchOutcome::Error(format!("HTTP {other}")),
    }
}

pub fn compute_rate_limit_backoff_ms(
    attempt: u32,
    retry_after_header: Option<&str>,
    jitter_seed: u64,
) -> u64 {
    if let Some(ra) = retry_after_header {
        if let Ok(secs) = ra.trim().parse::<u64>() {
            return (secs.min(300) * 1000) + (jitter_seed % 500);
        }
    }
    let shift = attempt.min(6);
    let base_ms = (1000_u64.saturating_mul(1_u64 << shift)).min(60_000);
    let jitter_ms = (jitter_seed.wrapping_mul(1103515245).wrapping_add(12345)) % 750;
    base_ms + jitter_ms
}

pub fn extract_snippet(raw_snippet: Option<&str>, raw_content: Option<&str>) -> String {
    for candidate in [raw_snippet, raw_content].into_iter().flatten() {
        if candidate.trim().is_empty() {
            continue;
        }
        let no_css = strip_inline_css_and_scripts(candidate);
        let no_tags = RE_HTML_TAGS.replace_all(&no_css, " ");
        let decoded = decode_html_entities(&no_tags);
        let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            let truncated: String = collapsed.chars().take(300).collect();
            return truncated;
        }
    }
    String::new()
}

pub fn is_youtube_short(url: &str, title: &str) -> bool {
    let u = url.to_ascii_lowercase();
    let t = title.to_ascii_lowercase();
    let is_yt = u.contains("youtube.com") || u.contains("youtu.be");
    if u.contains("/shorts/") || t.contains("#shorts") || t.contains("#ytshorts") {
        return is_yt || u.contains("/shorts/") || t.contains("#shorts") || t.contains("#ytshorts");
    }
    false
}

pub fn parse_feed_date(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(trimmed) {
        return Some(dt.timestamp());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    if let Ok(naive) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return naive
            .and_hms_opt(0, 0, 0)
            .map(|ndt| ndt.and_utc().timestamp());
    }
    None
}

pub fn discover_feed_url_from_html(html: &str, base_url: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    for el in doc.select(&SEL_ALT_FEED) {
        let typ = el.value().attr("type").unwrap_or("").to_ascii_lowercase();
        let rel = el.value().attr("rel").unwrap_or("").to_ascii_lowercase();
        if (rel.contains("alternate") || typ.contains("rss") || typ.contains("atom"))
            && (typ.contains("rss")
                || typ.contains("atom")
                || typ.contains("feed+json")
                || typ.contains("xml"))
        {
            if let Some(href) = el.value().attr("href") {
                if let Some(safe) = resolve_and_validate_url(href, Some(base_url)) {
                    return Some(safe);
                }
            }
        }
    }
    None
}

fn local_tag_name(raw_name: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw_name).to_ascii_lowercase();
    s.to_string()
}

fn attr_val(e: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr.key.as_ref().eq_ignore_ascii_case(name) {
            return Some(String::from_utf8_lossy(&attr.value).into_owned());
        }
    }
    None
}

fn parse_json_feed(bytes: &[u8], base_url: Option<&str>) -> Result<ParsedFeedResult, String> {
    let val: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid JSON Feed: {e}"))?;
    let version = val
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !version.contains("jsonfeed.org") && val.get("items").is_none() {
        return Err("Not a JSON Feed".to_string());
    }

    let title = val
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let site_url = val
        .get("home_page_url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let description = val
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let mut items = Vec::new();
    if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
        for obj in arr {
            let raw_url = obj
                .get("url")
                .or_else(|| obj.get("external_url"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let resolved_url = if let Some(b) = base_url {
                url::Url::parse(b)
                    .ok()
                    .and_then(|bu| bu.join(raw_url).ok())
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| raw_url.to_string())
            } else {
                raw_url.to_string()
            };
            let url = clean_url(&resolved_url);
            let item_title = decode_html_entities(
                obj.get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Untitled")
                    .trim(),
            );
            if is_youtube_short(&url, &item_title) {
                continue;
            }
            let guid = obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or(&url)
                .to_string();
            let content_html = obj
                .get("content_html")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let content_text = obj.get("content_text").and_then(|v| v.as_str());
            let summary = obj.get("summary").and_then(|v| v.as_str());
            let snippet_str = extract_snippet(summary.or(content_text), content_html.as_deref());
            let author = obj
                .get("authors")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|a| a.get("name"))
                .and_then(|n| n.as_str())
                .or_else(|| {
                    obj.get("author")
                        .and_then(|a| a.get("name"))
                        .and_then(|n| n.as_str())
                })
                .map(|s| s.to_string());
            let published_at = obj
                .get("date_published")
                .and_then(|d| d.as_str())
                .and_then(parse_feed_date);
            let video_id = RE_YT_VIDEO.captures(&url).map(|c| c[1].to_string());
            let media_type = if video_id.is_some() {
                "video".to_string()
            } else {
                "article".to_string()
            };

            items.push(ParsedItem {
                guid,
                title: item_title,
                url,
                author,
                snippet: if snippet_str.is_empty() {
                    None
                } else {
                    Some(snippet_str)
                },
                content: content_html,
                published_at,
                media_type,
                video_id,
                thumbnail_url: obj
                    .get("image")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            });
        }
    }

    Ok(ParsedFeedResult {
        title,
        site_url,
        description,
        items,
        ..Default::default()
    })
}

/// Zero-copy streaming RSS 2.0, Atom 1.0, RDF, and JSON Feed parser.
pub fn parse_feed_bytes(bytes: &[u8], base_url: Option<&str>) -> Result<ParsedFeedResult, String> {
    let trimmed_start = bytes.iter().copied().find(|b| !b.is_ascii_whitespace());
    if trimmed_start == Some(b'{') {
        return parse_json_feed(bytes, base_url);
    }

    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);

    let mut buf = Vec::with_capacity(512);
    let mut stack: Vec<String> = Vec::with_capacity(12);

    let mut feed_title = String::new();
    let mut site_url: Option<String> = None;
    let mut feed_desc: Option<String> = None;
    let mut items: Vec<ParsedItem> = Vec::new();

    #[derive(Default)]
    struct RawEntry {
        guid: String,
        title: String,
        link: String,
        author: Option<String>,
        description: Option<String>,
        content: Option<String>,
        pub_date: Option<String>,
        video_id: Option<String>,
        thumbnail_url: Option<String>,
        media_type: Option<String>,
    }

    let mut current: Option<RawEntry> = None;

    let finalize_entry = |entry: RawEntry, base: Option<&str>| -> Option<ParsedItem> {
        let resolved_link = if entry.link.starts_with("http://") || entry.link.starts_with("https://") {
            entry.link.clone()
        } else if let Some(b) = base {
            url::Url::parse(b)
                .ok()
                .and_then(|bu| bu.join(&entry.link).ok())
                .map(|u| u.to_string())
                .unwrap_or_else(|| entry.link.clone())
        } else {
            entry.link.clone()
        };

        let url = if resolved_link.is_empty() && entry.video_id.is_some() {
            format!(
                "https://www.youtube.com/watch?v={}",
                entry.video_id.as_deref().unwrap_or("")
            )
        } else {
            clean_url(&resolved_link)
        };

        let title = decode_html_entities(entry.title.trim());
        if title.is_empty() && url.is_empty() {
            return None;
        }
        if is_youtube_short(&url, &title) {
            return None;
        }

        let guid = if !entry.guid.trim().is_empty() {
            entry.guid.trim().to_string()
        } else if !url.is_empty() {
            url.clone()
        } else {
            title.clone()
        };

        let video_id = entry
            .video_id
            .or_else(|| RE_YT_VIDEO.captures(&url).map(|c| c[1].to_string()));
        let media_type = if video_id.is_some() {
            "video".to_string()
        } else {
            entry.media_type.unwrap_or_else(|| "article".to_string())
        };

        let snippet_str = extract_snippet(entry.description.as_deref(), entry.content.as_deref());
        let published_at = entry.pub_date.as_deref().and_then(parse_feed_date);

        Some(ParsedItem {
            guid,
            title,
            url,
            author: entry
                .author
                .map(|a| decode_html_entities(a.trim()))
                .filter(|a| !a.is_empty()),
            snippet: if snippet_str.is_empty() {
                None
            } else {
                Some(snippet_str)
            },
            content: entry.content.or(entry.description),
            published_at,
            media_type,
            video_id,
            thumbnail_url: entry.thumbnail_url,
        })
    };

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let tag = local_tag_name(e.name().as_ref());
                if tag == "item" || tag == "entry" {
                    current = Some(RawEntry::default());
                } else if tag == "link" {
                    if let Some(href) = attr_val(e, b"href") {
                        let rel = attr_val(e, b"rel").unwrap_or_else(|| "alternate".to_string());
                        if rel == "alternate" || rel.is_empty() {
                            if let Some(ref mut cur) = current {
                                if cur.link.is_empty() {
                                    cur.link = href;
                                }
                            } else if site_url.is_none() {
                                site_url = Some(href);
                            }
                        }
                    }
                } else if (tag == "media:thumbnail" || tag == "thumbnail") && current.is_some() {
                    if let Some(u) = attr_val(e, b"url") {
                        if let Some(ref mut cur) = current {
                            cur.thumbnail_url = Some(u);
                        }
                    }
                } else if tag == "enclosure" && current.is_some() {
                    if let Some(t) = attr_val(e, b"type") {
                        if t.starts_with("audio/") {
                            if let Some(ref mut cur) = current {
                                cur.media_type = Some("podcast".to_string());
                            }
                        }
                    }
                }
                stack.push(tag);
            }
            Ok(Event::Empty(ref e)) => {
                let tag = local_tag_name(e.name().as_ref());
                if tag == "link" {
                    if let Some(href) = attr_val(e, b"href") {
                        let rel = attr_val(e, b"rel").unwrap_or_else(|| "alternate".to_string());
                        if rel == "alternate" || rel.is_empty() {
                            if let Some(ref mut cur) = current {
                                if cur.link.is_empty() {
                                    cur.link = href;
                                }
                            } else if site_url.is_none() {
                                site_url = Some(href);
                            }
                        }
                    }
                } else if (tag == "media:thumbnail" || tag == "thumbnail") && current.is_some() {
                    if let Some(u) = attr_val(e, b"url") {
                        if let Some(ref mut cur) = current {
                            cur.thumbnail_url = Some(u);
                        }
                    }
                } else if tag == "enclosure" && current.is_some() {
                    if let Some(t) = attr_val(e, b"type") {
                        if t.starts_with("audio/") {
                            if let Some(ref mut cur) = current {
                                cur.media_type = Some("podcast".to_string());
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(ref e)) => {
                let raw_txt = e
                    .unescape()
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| String::from_utf8_lossy(e.as_ref()).into_owned());
                if !raw_txt.is_empty() {
                    if let Some(top) = stack.last().map(|s| s.as_str()) {
                        let parent = stack
                            .len()
                            .checked_sub(2)
                            .and_then(|idx| stack.get(idx))
                            .map(|s| s.as_str())
                            .unwrap_or("");
                        if let Some(ref mut cur) = current {
                            match top {
                                "title" if cur.title.is_empty() => cur.title = raw_txt,
                                "link" if cur.link.is_empty() => cur.link = raw_txt,
                                "guid" | "id" if cur.guid.is_empty() => cur.guid = raw_txt,
                                "dc:creator" | "creator" | "author" => cur.author = Some(raw_txt),
                                "name" if parent == "author" => cur.author = Some(raw_txt),
                                "description" | "summary" | "media:description" => {
                                    cur.description = Some(raw_txt)
                                }
                                "content:encoded" | "encoded" | "content" => {
                                    cur.content = Some(raw_txt)
                                }
                                "pubdate" | "published" | "updated" | "dc:date" => {
                                    if cur.pub_date.is_none() {
                                        cur.pub_date = Some(raw_txt);
                                    }
                                }
                                "yt:videoid" | "videoid" => cur.video_id = Some(raw_txt),
                                _ => {}
                            }
                        } else {
                            match top {
                                "title" if feed_title.is_empty() => {
                                    feed_title = decode_html_entities(&raw_txt)
                                }
                                "link" if site_url.is_none() => site_url = Some(raw_txt),
                                "description" | "subtitle" if feed_desc.is_none() => {
                                    feed_desc = Some(decode_html_entities(&raw_txt))
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            Ok(Event::CData(ref e)) => {
                let raw_txt = String::from_utf8_lossy(e.as_ref()).into_owned();
                if let Some(top) = stack.last().map(|s| s.as_str()) {
                    if let Some(ref mut cur) = current {
                        match top {
                            "title" if cur.title.is_empty() => cur.title = raw_txt,
                            "description" | "summary" => cur.description = Some(raw_txt),
                            "content:encoded" | "encoded" | "content" => {
                                cur.content = Some(raw_txt)
                            }
                            "dc:creator" | "author" => cur.author = Some(raw_txt),
                            _ => {}
                        }
                    } else if top == "title" && feed_title.is_empty() {
                        feed_title = decode_html_entities(&raw_txt);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = local_tag_name(e.name().as_ref());
                if tag == "item" || tag == "entry" {
                    if let Some(entry) = current.take() {
                        if let Some(parsed) = finalize_entry(entry, base_url) {
                            items.push(parsed);
                        }
                    }
                }
                if let Some(pos) = stack.iter().rposition(|t| t == &tag) {
                    stack.truncate(pos);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML parse error: {e}")),
            _ => {}
        }
        buf.clear();
    }

    if feed_title.is_empty() && items.is_empty() {
        return Err("Empty or unrecognized feed document".to_string());
    }

    Ok(ParsedFeedResult {
        title: feed_title,
        site_url,
        description: feed_desc,
        items,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss2_with_cdata_css_strip_tracking_cleanup_and_shorts_exclusion() {
        let xml = br#"<?xml version="1.0"?>
        <rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
          <channel>
            <title>Security &amp; Rust</title>
            <link>https://sec.example.com</link>
            <item>
              <guid>item-1</guid>
              <title><![CDATA[Memory Safety &amp; Speed]]></title>
              <link>https://sec.example.com/p/1?utm_source=rss&amp;fbclid=999</link>
              <dc:creator>Harry</dc:creator>
              <pubDate>Sun, 13 Dec 2026 20:00:00 GMT</pubDate>
              <description><![CDATA[<style>.kadence-column{padding:8px;}</style><p>Clean excerpt body here.</p>]]></description>
              <content:encoded><![CDATA[<p>Full article HTML</p>]]></content:encoded>
            </item>
            <item>
              <guid>short-1</guid>
              <title>Quick Short #shorts</title>
              <link>https://www.youtube.com/shorts/12345678901</link>
            </item>
          </channel>
        </rss>"#;

        let res = parse_feed_bytes(xml, None).expect("rss parsed");
        assert_eq!(res.title, "Security & Rust");
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].url, "https://sec.example.com/p/1");
        assert_eq!(res.items[0].snippet.as_deref(), Some("Clean excerpt body here."));
        assert_eq!(res.items[0].author.as_deref(), Some("Harry"));
        assert!(res.items[0].published_at.is_some());
    }

    #[test]
    fn parses_youtube_atom_and_json_feed() {
        let atom = br#"<?xml version="1.0" encoding="UTF-8"?>
        <feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom">
          <title>Rust Channel</title>
          <entry>
            <id>yt:video:dQw4w9WgXcQ</id>
            <yt:videoId>dQw4w9WgXcQ</yt:videoId>
            <title>Deep Dive Talk</title>
            <link rel="alternate" href="https://www.youtube.com/watch?v=dQw4w9WgXcQ"/>
            <author><name>Speaker</name></author>
            <published>2026-12-13T18:00:00+00:00</published>
          </entry>
        </feed>"#;
        let parsed = parse_feed_bytes(atom, None).expect("atom");
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].media_type, "video");
        assert_eq!(parsed.items[0].video_id.as_deref(), Some("dQw4w9WgXcQ"));

        let jf = br#"{"version":"https://jsonfeed.org/version/1.1","title":"JSON Blog","items":[{"id":"j1","title":"Post 1","url":"https://blog.example.org/p1?utm_medium=feed","content_html":"<p>Hello world</p>"}]}"#;
        let parsed_jf = parse_feed_bytes(jf, None).expect("json feed");
        assert_eq!(parsed_jf.items.len(), 1);
        assert_eq!(parsed_jf.items[0].url, "https://blog.example.org/p1");
    }

    #[test]
    fn backlog_item2_classifies_402_403_429_and_discovers_html_feed_safely() {
        let paywalled = classify_http_feed_response(402, b"Paywall", "https://news.example.com", None, None, None, 0);
        assert!(matches!(
            paywalled,
            FeedFetchOutcome::PaywalledOrRestricted { http_status: 402, .. }
        ));

        let forbidden = classify_http_feed_response(403, b"Forbidden", "https://news.example.com", None, None, None, 0);
        assert!(matches!(
            forbidden,
            FeedFetchOutcome::PaywalledOrRestricted { http_status: 403, .. }
        ));

        let rl = classify_http_feed_response(429, b"", "https://news.example.com", Some("5"), None, None, 1);
        if let FeedFetchOutcome::RateLimited { retry_after_ms } = rl {
            assert!((5000..5600).contains(&retry_after_ms));
        } else {
            panic!("Expected RateLimited");
        }

        let html = br#"<html><head><link rel="alternate" type="application/rss+xml" href="/rss.xml"></head><body>Welcome</body></html>"#;
        let disc = classify_http_feed_response(200, html, "https://blog.example.com", None, None, None, 0);
        assert_eq!(
            disc,
            FeedFetchOutcome::DiscoveredAlternateFeed {
                feed_url: "https://blog.example.com/rss.xml".to_string()
            }
        );

        let ssrf_html = br#"<html><head><link rel="alternate" type="application/rss+xml" href="http://169.254.169.254/rss.xml"></head></html>"#;
        assert!(discover_feed_url_from_html(
            &String::from_utf8_lossy(ssrf_html),
            "https://blog.example.com"
        )
        .is_none());
    }
}
