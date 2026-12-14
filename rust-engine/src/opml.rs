use crate::db::FeedWithCounts;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedFeedOutline {
    pub title: String,
    pub xml_url: String,
    pub html_url: Option<String>,
    pub category: String,
}

fn extract_outline_attrs(e: &BytesStart<'_>) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
    let mut title = None;
    let mut text = None;
    let mut xml_url = None;
    let mut html_url = None;

    for attr in e.attributes().flatten() {
        let key = attr.key.as_ref();
        let val = attr
            .unescape_value()
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| String::from_utf8_lossy(&attr.value).into_owned());

        if key.eq_ignore_ascii_case(b"title") {
            title = Some(val);
        } else if key.eq_ignore_ascii_case(b"text") {
            text = Some(val);
        } else if key.eq_ignore_ascii_case(b"xmlUrl") {
            xml_url = Some(val);
        } else if key.eq_ignore_ascii_case(b"htmlUrl") {
            html_url = Some(val);
        }
    }

    (title, text, xml_url, html_url)
}

pub fn parse_opml(opml_xml: &str) -> Vec<ParsedFeedOutline> {
    let mut reader = Reader::from_str(opml_xml);
    reader.config_mut().trim_text(true);

    let mut results = Vec::new();
    let mut category_stack: Vec<String> = vec!["General".to_string()];
    // Track whether each open <outline> pushed a category onto category_stack
    let mut outline_pushed_category: Vec<bool> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref().eq_ignore_ascii_case(b"outline") => {
                let (title_attr, text_attr, xml_url, html_url) = extract_outline_attrs(e);
                let current_cat = category_stack
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "General".to_string());

                if let Some(url) = xml_url
                    .as_ref()
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty() && crate::ssrf::validate_safe_url(u).is_ok())
                {
                    let resolved_title = title_attr
                        .or(text_attr)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Untitled Feed".to_string());
                    let safe_html_url = html_url
                        .map(|u| u.trim().to_string())
                        .filter(|u| !u.is_empty() && crate::ssrf::validate_safe_url(u).is_ok());
                    results.push(ParsedFeedOutline {
                        title: resolved_title,
                        xml_url: url,
                        html_url: safe_html_url,
                        category: current_cat,
                    });
                    outline_pushed_category.push(false);
                } else if xml_url.as_deref().map(|u| !u.trim().is_empty()).unwrap_or(false) {
                    // Unsafe/blocked xmlUrl — skip feed without pushing a category
                    outline_pushed_category.push(false);
                } else {
                    let sub_cat = text_attr
                        .or(title_attr)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(current_cat);
                    category_stack.push(sub_cat);
                    outline_pushed_category.push(true);
                }
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref().eq_ignore_ascii_case(b"outline") => {
                let (title_attr, text_attr, xml_url, html_url) = extract_outline_attrs(e);
                if let Some(url) = xml_url
                    .as_ref()
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty() && crate::ssrf::validate_safe_url(u).is_ok())
                {
                    let resolved_title = title_attr
                        .or(text_attr)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Untitled Feed".to_string());
                    let current_cat = category_stack
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "General".to_string());
                    let safe_html_url = html_url
                        .map(|u| u.trim().to_string())
                        .filter(|u| !u.is_empty() && crate::ssrf::validate_safe_url(u).is_ok());
                    results.push(ParsedFeedOutline {
                        title: resolved_title,
                        xml_url: url,
                        html_url: safe_html_url,
                        category: current_cat,
                    });
                }
            }
            Ok(Event::End(ref e)) if e.name().as_ref().eq_ignore_ascii_case(b"outline") => {
                if let Some(true) = outline_pushed_category.pop() {
                    if category_stack.len() > 1 {
                        category_stack.pop();
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    results
}

pub fn export_opml(feeds: &[FeedWithCounts]) -> String {
    let mut grouped: BTreeMap<String, Vec<&FeedWithCounts>> = BTreeMap::new();
    for feed in feeds {
        let cat = if feed.category.trim().is_empty() {
            "General".to_string()
        } else {
            feed.category.clone()
        };
        grouped.entry(cat).or_default().push(feed);
    }

    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    let _ = writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)));

    let mut opml_start = BytesStart::new("opml");
    opml_start.push_attribute(("version", "2.0"));
    let _ = writer.write_event(Event::Start(opml_start));

    let _ = writer.write_event(Event::Start(BytesStart::new("head")));
    let _ = writer.write_event(Event::Start(BytesStart::new("title")));
    let _ = writer.write_event(Event::Text(quick_xml::events::BytesText::new(
        "Synapse RSS++ Subscriptions",
    )));
    let _ = writer.write_event(Event::End(BytesEnd::new("title")));
    let _ = writer.write_event(Event::End(BytesEnd::new("head")));

    let _ = writer.write_event(Event::Start(BytesStart::new("body")));
    for (category, cat_feeds) in grouped {
        let mut cat_outline = BytesStart::new("outline");
        cat_outline.push_attribute(("text", category.as_str()));
        cat_outline.push_attribute(("title", category.as_str()));
        let _ = writer.write_event(Event::Start(cat_outline));

        for feed in cat_feeds {
            let mut item = BytesStart::new("outline");
            item.push_attribute(("type", "rss"));
            item.push_attribute(("text", feed.title.as_str()));
            item.push_attribute(("title", feed.title.as_str()));
            item.push_attribute(("xmlUrl", feed.feed_url.as_str()));
            if let Some(ref site_url) = feed.site_url {
                if !site_url.trim().is_empty() {
                    item.push_attribute(("htmlUrl", site_url.as_str()));
                }
            }
            let _ = writer.write_event(Event::Empty(item));
        }

        let _ = writer.write_event(Event::End(BytesEnd::new("outline")));
    }
    let _ = writer.write_event(Event::End(BytesEnd::new("body")));
    let _ = writer.write_event(Event::End(BytesEnd::new("opml")));

    String::from_utf8(writer.into_inner().into_inner()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_feed(title: &str, url: &str, site: Option<&str>, cat: &str) -> FeedWithCounts {
        FeedWithCounts {
            id: "id-1".to_string(),
            title: title.to_string(),
            feed_url: url.to_string(),
            site_url: site.map(ToString::to_string),
            category: cat.to_string(),
            feed_type: "rss".to_string(),
            editorial_type: "independent".to_string(),
            auto_full_fetch: false,
            is_muted: false,
            is_audit_whitelisted: false,
            error_count: 0,
            last_error: None,
            last_fetched_at: None,
            created_at: 0,
            total_articles: 0,
            unread_count: 0,
            engaged_count: 0,
            last_post_at: None,
        }
    }

    #[test]
    fn parses_nested_folders_flat_outlines_and_xml_entities() {
        let opml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <opml version="2.0">
          <head><title>Test</title></head>
          <body>
            <outline text="Flat &amp; Clean" xmlUrl="https://flat.example.com/rss" htmlUrl="https://flat.example.com"/>
            <outline text="Security &amp; Cyber">
              <outline title="Krebs &amp; Co" xmlUrl="https://krebs.example.com/feed.xml"/>
              <outline text="Nested Sub">
                <outline text="Deep Feed" xmlUrl="https://deep.example.com/atom.xml"/>
              </outline>
              <outline text="Back In Security" xmlUrl="https://sec.example.com/rss"/>
            </outline>
          </body>
        </opml>"#;

        let parsed = parse_opml(opml);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].title, "Flat & Clean");
        assert_eq!(parsed[0].category, "General");
        assert_eq!(parsed[0].html_url.as_deref(), Some("https://flat.example.com"));

        assert_eq!(parsed[1].title, "Krebs & Co");
        assert_eq!(parsed[1].category, "Security & Cyber");

        assert_eq!(parsed[2].title, "Deep Feed");
        assert_eq!(parsed[2].category, "Nested Sub");

        assert_eq!(parsed[3].title, "Back In Security");
        assert_eq!(parsed[3].category, "Security & Cyber");
    }

    #[test]
    fn round_trips_export_and_parse_with_escaping() {
        let feeds = vec![
            sample_feed(
                "AI & Systems",
                "https://ai.example.com/rss?a=1&b=2",
                Some("https://ai.example.com"),
                "AI",
            ),
            sample_feed(
                "Security Weekly",
                "https://sec.example.com/feed",
                None,
                "Security",
            ),
        ];

        let xml = export_opml(&feeds);
        assert!(xml.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("AI &amp; Systems"));

        let reparsed = parse_opml(&xml);
        assert_eq!(reparsed.len(), 2);
        assert_eq!(reparsed[0].title, "AI & Systems");
        assert_eq!(reparsed[0].xml_url, "https://ai.example.com/rss?a=1&b=2");
        assert_eq!(reparsed[0].category, "AI");
        assert_eq!(reparsed[1].title, "Security Weekly");
        assert_eq!(reparsed[1].category, "Security");
    }

    #[test]
    fn rejects_ssrf_and_unsafe_urls_in_opml() {
        let opml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <opml version="2.0">
          <body>
            <outline text="Safe Feed" xmlUrl="https://safe.example.com/feed.xml" htmlUrl="https://safe.example.com" />
            <outline text="Localhost SSRF" xmlUrl="http://127.0.0.1:8080/admin" />
            <outline text="Metadata SSRF" xmlUrl="http://169.254.169.254/latest/meta-data/" />
            <outline text="Bad Scheme" xmlUrl="javascript:alert(1)" />
            <outline text="File Scheme" xmlUrl="file:///etc/passwd" />
          </body>
        </opml>"#;

        let parsed = parse_opml(opml);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Safe Feed");
        assert_eq!(parsed[0].xml_url, "https://safe.example.com/feed.xml");
    }
}
