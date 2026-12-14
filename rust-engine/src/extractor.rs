use crate::cleaner::{
    clean_article_html, clean_article_markdown, clean_url, decode_html_entities,
};
use crate::ssrf::resolve_and_validate_url;
use ego_tree::NodeRef;
use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};

static SEL_TITLE: Lazy<Selector> = Lazy::new(|| Selector::parse("title").unwrap());
static SEL_OG_TITLE: Lazy<Selector> =
    Lazy::new(|| Selector::parse(r#"meta[property="og:title"]"#).unwrap());
static SEL_AUTHOR: Lazy<Selector> = Lazy::new(|| {
    Selector::parse(r#"meta[name="author"], meta[property="article:author"], [rel="author"]"#)
        .unwrap()
});
static SEL_DESC: Lazy<Selector> = Lazy::new(|| {
    Selector::parse(r#"meta[property="og:description"], meta[name="description"]"#).unwrap()
});
static SEL_SITE_NAME: Lazy<Selector> =
    Lazy::new(|| Selector::parse(r#"meta[property="og:site_name"]"#).unwrap());
static SEL_PUB_TIME: Lazy<Selector> = Lazy::new(|| {
    Selector::parse(r#"meta[property="article:published_time"], time[datetime]"#).unwrap()
});
static SEL_CANONICAL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(r#"link[rel="canonical"]"#).unwrap());
static SEL_OG_URL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(r#"meta[property="og:url"]"#).unwrap());
static SEL_TWITTER_URL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(r#"meta[name="twitter:url"], meta[property="twitter:url"]"#).unwrap());
static SEL_P: Lazy<Selector> = Lazy::new(|| Selector::parse("p").unwrap());
static SEL_A: Lazy<Selector> = Lazy::new(|| Selector::parse("a").unwrap());
static SEL_IFRAME: Lazy<Selector> = Lazy::new(|| Selector::parse("iframe[src]").unwrap());
static RE_YT_ID: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?:youtube\.com/embed/|youtube-nocookie\.com/embed/|watch\?v=|youtu\.be/)([a-zA-Z0-9_-]{11})")
        .unwrap()
});

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedArticle {
    pub title: String,
    pub byline: Option<String>,
    pub excerpt: Option<String>,
    pub content_html: String,
    pub content_markdown: String,
    pub site_name: Option<String>,
    pub published_time: Option<String>,
    pub canonical_url: Option<String>,
    pub video_id: Option<String>,
}

pub fn is_challenge_or_captcha(title: &str, content: &str) -> bool {
    let t = title.to_ascii_lowercase();
    let c = content.to_ascii_lowercase();
    const MARKERS: [&str; 10] = [
        "just a moment...",
        "attention required!",
        "performing security verification",
        "verify you are not a bot",
        "warning: this page maybe requiring captcha",
        "cloudflare ray id",
        "cf-browser-verification",
        "access denied |",
        "enable javascript and cookies to continue",
        "checking your browser",
    ];
    MARKERS.iter().any(|m| t.contains(m) || c.contains(m))
}

pub fn is_stub_or_blocked(title: &str, markdown: &str) -> bool {
    if is_challenge_or_captcha(title, markdown) {
        return true;
    }
    markdown.trim().chars().count() < 40
}

/// Implements Synapse BACKLOG Item #1:
/// Resolves canonical URL from `<link rel="canonical">`, falling back to
/// `meta[property="og:url"]` and `meta[name="twitter:url"]`, validating every candidate
/// through `resolve_and_validate_url` (SSRF guard) and stripping tracking params.
pub fn discover_canonical_url(doc: &Html, base_url: Option<&str>) -> Option<String> {
    let candidates = [
        doc.select(&SEL_CANONICAL)
            .next()
            .and_then(|el| el.value().attr("href")),
        doc.select(&SEL_OG_URL)
            .next()
            .and_then(|el| el.value().attr("content")),
        doc.select(&SEL_TWITTER_URL)
            .next()
            .and_then(|el| el.value().attr("content")),
    ];

    for raw in candidates.into_iter().flatten() {
        if let Some(safe) = resolve_and_validate_url(raw, base_url) {
            return Some(clean_url(&safe));
        }
    }
    None
}

fn score_element(el: &ElementRef<'_>) -> i64 {
    let tag = el.value().name();
    let class_id = format!(
        "{} {}",
        el.value().attr("class").unwrap_or(""),
        el.value().attr("id").unwrap_or("")
    )
    .to_ascii_lowercase();

    if matches!(tag, "nav" | "footer" | "header" | "aside" | "form" | "script" | "style") {
        return -500;
    }

    let mut score: i64 = match tag {
        "article" => 80,
        "main" => 50,
        "section" => 15,
        _ => 0,
    };

    for pos in ["article", "post-content", "entry-content", "article-body", "prose", "story", "markdown"] {
        if class_id.contains(pos) {
            score += 45;
        }
    }
    for neg in ["sidebar", "comment", "footer", "nav", "menu", "cookie", "banner", "promo", "related"] {
        if class_id.contains(neg) {
            score -= 60;
        }
    }

    let p_chars: usize = el
        .select(&SEL_P)
        .map(|p| p.text().collect::<String>().trim().len())
        .sum();
    let total_text_len = el.text().collect::<String>().trim().len().max(1);
    let link_text_len: usize = el
        .select(&SEL_A)
        .map(|a| a.text().collect::<String>().trim().len())
        .sum();

    score += (p_chars / 25) as i64;
    score += (total_text_len / 60) as i64;

    let link_density_pct = (link_text_len * 100) / total_text_len;
    if link_density_pct > 45 {
        score -= (link_density_pct as i64) * 2;
    }

    score
}

fn collect_inline_text(node: NodeRef<'_, Node>) -> String {
    let mut buf = String::new();
    for child in node.children() {
        render_node_to_md(child, &mut buf, true);
    }
    buf.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn render_table_to_gfm(table_el: ElementRef<'_>) -> String {
    let tr_sel = Selector::parse("tr").unwrap();
    let cell_sel = Selector::parse("th, td").unwrap();
    let mut rows: Vec<Vec<String>> = Vec::new();

    for tr in table_el.select(&tr_sel) {
        let cells: Vec<String> = tr
            .select(&cell_sel)
            .map(|c| {
                collect_inline_text(*c)
                    .replace('|', "\\|")
                    .trim()
                    .to_string()
            })
            .collect();
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    if rows.is_empty() {
        return String::new();
    }

    let col_count = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let mut out = String::from("\n\n");
    for (idx, mut row) in rows.into_iter().enumerate() {
        while row.len() < col_count {
            row.push(String::new());
        }
        out.push_str(&format!("| {} |\n", row.join(" | ")));
        if idx == 0 {
            let sep = vec!["---"; col_count].join(" | ");
            out.push_str(&format!("| {} |\n", sep));
        }
    }
    out.push('\n');
    out
}

fn render_node_to_md(node: NodeRef<'_, Node>, out: &mut String, inline_mode: bool) {
    match node.value() {
        Node::Text(t) => {
            let txt = t.text.as_ref();
            if inline_mode {
                out.push_str(txt);
            } else {
                let collapsed = txt.replace(['\r', '\n', '\t'], " ");
                out.push_str(&collapsed);
            }
        }
        Node::Element(el) => {
            let tag = el.name();
            if matches!(
                tag,
                "script" | "style" | "noscript" | "nav" | "footer" | "aside" | "form" | "button"
            ) {
                return;
            }

            if tag == "table" {
                if let Some(el_ref) = ElementRef::wrap(node) {
                    out.push_str(&render_table_to_gfm(el_ref));
                }
                return;
            }

            if tag == "pre" {
                if let Some(el_ref) = ElementRef::wrap(node) {
                    let code_sel = Selector::parse("code").unwrap();
                    let lang = el_ref
                        .select(&code_sel)
                        .next()
                        .and_then(|c| c.value().attr("class"))
                        .and_then(|cls| {
                            cls.split_whitespace().find_map(|tok| {
                                tok.strip_prefix("language-")
                                    .or_else(|| tok.strip_prefix("lang-"))
                            })
                        })
                        .unwrap_or("");
                    let raw_code: String = el_ref.text().collect();
                    out.push_str(&format!("\n\n```{}\n{}\n```\n\n", lang, raw_code.trim()));
                }
                return;
            }

            if tag == "iframe" {
                if let Some(src) = el.attr("src") {
                    if let Some(caps) = RE_YT_ID.captures(src) {
                        out.push_str(&format!(
                            "\n\nhttps://www.youtube.com/watch?v={}\n\n",
                            &caps[1]
                        ));
                    }
                }
                return;
            }

            if tag == "br" {
                out.push('\n');
                return;
            }
            if tag == "hr" {
                out.push_str("\n\n---\n\n");
                return;
            }
            if tag == "img" {
                if let Some(src) = el.attr("src") {
                    let alt = el.attr("alt").unwrap_or("");
                    out.push_str(&format!("![{}]({})", alt.trim(), src.trim()));
                }
                return;
            }

            match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag[1..].parse::<usize>().unwrap_or(2);
                    let heading_txt = collect_inline_text(node);
                    if !heading_txt.is_empty() {
                        out.push_str(&format!("\n\n{} {}\n\n", "#".repeat(level), heading_txt));
                    }
                }
                "p" => {
                    let mut inner = String::new();
                    for child in node.children() {
                        render_node_to_md(child, &mut inner, false);
                    }
                    let trimmed = inner.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !trimmed.is_empty() {
                        out.push_str("\n\n");
                        out.push_str(&trimmed);
                        out.push_str("\n\n");
                    }
                }
                "li" => {
                    let mut inner = String::new();
                    for child in node.children() {
                        render_node_to_md(child, &mut inner, true);
                    }
                    let trimmed = inner.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !trimmed.is_empty() {
                        let clean_item = trimmed
                            .strip_prefix("* ")
                            .or_else(|| trimmed.strip_prefix("- "))
                            .unwrap_or(&trimmed);
                        out.push_str(&format!("\n- {}", clean_item));
                    }
                }
                "ul" | "ol" => {
                    out.push('\n');
                    for child in node.children() {
                        render_node_to_md(child, out, false);
                    }
                    out.push('\n');
                }
                "blockquote" => {
                    let txt = collect_inline_text(node);
                    if !txt.is_empty() {
                        out.push_str(&format!("\n\n> {}\n\n", txt));
                    }
                }
                "strong" | "b" => {
                    let txt = collect_inline_text(node);
                    if !txt.is_empty() {
                        out.push_str(&format!(" **{}** ", txt));
                    }
                }
                "em" | "i" => {
                    let txt = collect_inline_text(node);
                    if !txt.is_empty() {
                        out.push_str(&format!(" _{}_ ", txt));
                    }
                }
                "code" => {
                    let txt = collect_inline_text(node);
                    if !txt.is_empty() {
                        out.push_str(&format!(" `{}` ", txt));
                    }
                }
                "a" => {
                    let txt = collect_inline_text(node);
                    if let Some(href) = el.attr("href") {
                        if !txt.is_empty() {
                            out.push_str(&format!(" [{}]({}) ", txt, href.trim()));
                        }
                    } else {
                        out.push_str(&txt);
                    }
                }
                _ => {
                    for child in node.children() {
                        render_node_to_md(child, out, inline_mode);
                    }
                }
            }
        }
        _ => {
            for child in node.children() {
                render_node_to_md(child, out, inline_mode);
            }
        }
    }
}

pub fn html_to_gfm_markdown(clean_html: &str) -> String {
    let frag = Html::parse_fragment(clean_html);
    let mut out = String::with_capacity(clean_html.len());
    render_node_to_md(*frag.root_element(), &mut out, false);
    clean_article_markdown(&out)
}

/// Zero-JSDOM Readability content extractor + Ammonia HTML sanitizer + GFM Markdown generator.
pub fn extract_from_html(raw_html: &str, page_url: Option<&str>) -> Option<ExtractedArticle> {
    if raw_html.trim().is_empty() {
        return None;
    }
    let doc = Html::parse_document(raw_html);

    let og_title = doc
        .select(&SEL_OG_TITLE)
        .next()
        .and_then(|e| e.value().attr("content"))
        .map(|s| decode_html_entities(s.trim()))
        .filter(|s| !s.is_empty());
    let tag_title = doc
        .select(&SEL_TITLE)
        .next()
        .map(|e| decode_html_entities(e.text().collect::<String>().trim()))
        .filter(|s| !s.is_empty());
    let title = og_title.or(tag_title).unwrap_or_else(|| "Untitled".to_string());

    let byline = doc
        .select(&SEL_AUTHOR)
        .next()
        .and_then(|e| {
            e.value()
                .attr("content")
                .map(|s| s.trim().to_string())
                .or_else(|| Some(e.text().collect::<String>().trim().to_string()))
        })
        .filter(|s| !s.is_empty());

    let excerpt = doc
        .select(&SEL_DESC)
        .next()
        .and_then(|e| e.value().attr("content"))
        .map(|s| decode_html_entities(s.trim()))
        .filter(|s| !s.is_empty());

    let site_name = doc
        .select(&SEL_SITE_NAME)
        .next()
        .and_then(|e| e.value().attr("content"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let published_time = doc
        .select(&SEL_PUB_TIME)
        .next()
        .and_then(|e| e.value().attr("content").or_else(|| e.value().attr("datetime")))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let canonical_url = discover_canonical_url(&doc, page_url);

    let video_id = doc.select(&SEL_IFRAME).find_map(|el| {
        el.value()
            .attr("src")
            .and_then(|src| RE_YT_ID.captures(src))
            .map(|c| c[1].to_string())
    });

    let candidate_sel = Selector::parse(
        "article, main, [role=\"main\"], .post-content, .article-body, .entry-content, div, section, body",
    )
    .unwrap();

    let mut best_el: Option<ElementRef<'_>> = None;
    let mut best_score = i64::MIN;
    for el in doc.select(&candidate_sel) {
        let s = score_element(&el);
        if s > best_score {
            best_score = s;
            best_el = Some(el);
        }
    }

    let winning_raw_html = best_el.map(|el| el.inner_html())?;
    let content_html = clean_article_html(&winning_raw_html);
    let content_markdown = html_to_gfm_markdown(&content_html);

    if is_challenge_or_captcha(&title, &content_markdown) {
        return None;
    }

    Some(ExtractedArticle {
        title,
        byline,
        excerpt,
        content_html,
        content_markdown,
        site_name,
        published_time,
        canonical_url,
        video_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_article_tables_fenced_code_and_youtube_without_nav_noise() {
        let html = r#"<!DOCTYPE html>
        <html>
          <head>
            <title>Site Wrapper | Rust Engine</title>
            <meta property="og:title" content="Rust Engine Deep Dive" />
            <meta name="author" content="Harry McLaren" />
            <meta property="og:site_name" content="LifeOS Engineering" />
            <link rel="canonical" href="https://example.org/posts/rust-engine?utm_source=tw" />
          </head>
          <body>
            <nav><a href="/">Home</a> <a href="/pricing">Pricing</a></nav>
            <article class="post-content">
              <h1>Rust Engine Deep Dive</h1>
              <p>Replacing virtual DOM instantiation in V8 cuts resident memory by 95 percent while increasing throughput.</p>
              <table>
                <tr><th>Engine</th><th>RAM</th></tr>
                <tr><td>JSDOM</td><td>330 MiB</td></tr>
                <tr><td>Rust</td><td>11 MiB</td></tr>
              </table>
              <pre><code class="language-rust">fn main() { println!("fast"); }</code></pre>
              <iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe>
            </article>
            <footer>Copyright 2026</footer>
          </body>
        </html>"#;

        let art = extract_from_html(html, Some("https://example.org")).expect("article");
        assert_eq!(art.title, "Rust Engine Deep Dive");
        assert_eq!(art.byline.as_deref(), Some("Harry McLaren"));
        assert_eq!(
            art.canonical_url.as_deref(),
            Some("https://example.org/posts/rust-engine")
        );
        assert_eq!(art.video_id.as_deref(), Some("dQw4w9WgXcQ"));
        assert!(art.content_markdown.contains("| Engine | RAM |"));
        assert!(art.content_markdown.contains("```rust"));
        assert!(art
            .content_markdown
            .contains("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(!art.content_markdown.contains("Pricing"));
    }

    #[test]
    fn backlog_item1_canonical_fallback_to_og_and_twitter_with_ssrf_guard() {
        let og_html = r#"<html><head><meta property="og:url" content="/articles/clean?fbclid=123"></head><body><article><p>Valid article body with plenty of prose text for extraction.</p></article></body></html>"#;
        let art = extract_from_html(og_html, Some("https://blog.example.com")).unwrap();
        assert_eq!(
            art.canonical_url.as_deref(),
            Some("https://blog.example.com/articles/clean")
        );

        let ssrf_html = r#"<html><head><link rel="canonical" href="http://127.0.0.1:8080/secret"><meta name="twitter:url" content="https://blog.example.com/safe-fallback"></head><body><article><p>Valid article body with plenty of prose text for extraction.</p></article></body></html>"#;
        let art2 = extract_from_html(ssrf_html, Some("https://blog.example.com")).unwrap();
        assert_eq!(
            art2.canonical_url.as_deref(),
            Some("https://blog.example.com/safe-fallback")
        );
    }

    #[test]
    fn rejects_cloudflare_turnstile_challenge_pages() {
        let html = r#"<html><head><title>Just a moment...</title></head><body><main><p>Verify you are not a bot before proceeding. Cloudflare Ray ID: 12345</p></main></body></html>"#;
        assert!(extract_from_html(html, Some("https://example.com")).is_none());
    }
}
