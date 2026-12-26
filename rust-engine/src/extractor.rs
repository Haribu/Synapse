use crate::cleaner::{
    clean_article_html, clean_article_markdown, clean_url, decode_html_entities,
    is_comments_only_content,
};
use crate::ssrf::{resolve_and_validate_url, safe_fetch, safe_fetch_article, validate_safe_url};
use std::time::Duration;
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

fn is_footer_or_sidebar_only(text: &str) -> bool {
    if text.chars().count() >= 1200 {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    let is_footer_stub = lower.contains("privacy notice")
        && (lower.contains("terms & conditions")
            || lower.contains("tripadvisor")
            || lower.contains("faq"));
    let is_checkpoint_sidebar = lower.contains("check point research publications");
    is_footer_stub || is_checkpoint_sidebar
}

fn escape_html_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn extract_xkcd_comic_from_doc(doc: &Html, page_url: Option<&str>) -> Option<ExtractedArticle> {
    let raw_url = page_url?;
    let parsed = url::Url::parse(raw_url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "xkcd.com" && host != "www.xkcd.com" {
        return None;
    }

    let comic_sel = Selector::parse("#comic img").ok()?;
    let img = doc.select(&comic_sel).next()?;
    let raw_src = img.value().attr("src")?.trim();
    if raw_src.is_empty() {
        return None;
    }

    let resolved_src = if raw_src.starts_with("//") {
        let candidate = format!("https:{raw_src}");
        if validate_safe_url(&candidate).is_err() {
            return None;
        }
        candidate
    } else {
        resolve_and_validate_url(raw_src, page_url)?
    };

    let alt = img
        .value()
        .attr("alt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("xkcd comic")
        .to_string();

    let ctitle_sel = Selector::parse("#ctitle").ok();
    let ctitle = ctitle_sel
        .as_ref()
        .and_then(|sel| doc.select(sel).next())
        .map(|el| decode_html_entities(el.text().collect::<String>().trim()))
        .filter(|s| !s.is_empty());
    let tag_title = doc
        .select(&SEL_TITLE)
        .next()
        .map(|el| decode_html_entities(el.text().collect::<String>().trim()))
        .filter(|s| !s.is_empty());
    let title = ctitle
        .or_else(|| {
            if alt != "xkcd comic" {
                Some(alt.clone())
            } else {
                None
            }
        })
        .or(tag_title)
        .unwrap_or_else(|| "xkcd".to_string());

    let hover_text = img
        .value()
        .attr("title")
        .map(|s| decode_html_entities(s.trim()))
        .unwrap_or_default();

    let content_html = if hover_text.is_empty() {
        format!(
            r#"<figure class="my-4"><img src="{}" alt="{}" referrerpolicy="no-referrer" /></figure>"#,
            escape_html_attr(&resolved_src),
            escape_html_attr(&alt)
        )
    } else {
        format!(
            r#"<figure class="my-4"><img src="{}" alt="{}" referrerpolicy="no-referrer" /><figcaption class="mt-3 text-sm italic text-slate-600 dark:text-slate-400">{}</figcaption></figure>"#,
            escape_html_attr(&resolved_src),
            escape_html_attr(&alt),
            escape_html_text(&hover_text)
        )
    };

    let content_markdown = if hover_text.is_empty() {
        format!("![{alt}]({resolved_src})")
    } else {
        format!("![{alt}]({resolved_src})\n\n> {hover_text}")
    };

    let excerpt = if hover_text.is_empty() {
        Some(alt)
    } else {
        Some(hover_text)
    };

    Some(ExtractedArticle {
        title,
        byline: None,
        excerpt,
        content_html,
        content_markdown,
        site_name: Some("xkcd".to_string()),
        published_time: None,
        canonical_url: Some(clean_url(raw_url)),
        video_id: None,
    })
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

static SEL_CHROME: Lazy<Selector> = Lazy::new(|| {
    Selector::parse("nav, header, footer, aside, form, menu, [role=\"navigation\"], [role=\"banner\"], [role=\"contentinfo\"]")
        .unwrap()
});
static SEL_ARTICLE: Lazy<Selector> = Lazy::new(|| Selector::parse("article").unwrap());

fn is_boilerplate_token(token: &str) -> bool {
    matches!(
        token,
        "nav"
            | "navbar"
            | "navigation"
            | "menu"
            | "menubar"
            | "submenu"
            | "masthead"
            | "site-header"
            | "site-footer"
            | "topbar"
            | "top-bar"
            | "breadcrumb"
            | "breadcrumbs"
            | "sidebar"
            | "share"
            | "share-bar"
            | "social"
            | "social-share"
            | "related"
            | "related-posts"
            | "promo"
            | "newsletter"
            | "subscribe"
            | "cookie"
            | "consent"
            | "sr-only"
            | "visually-hidden"
            | "screen-reader-text"
            | "advert"
            | "advertisement"
            | "ad-slot"
            | "adunit"
            | "ad-unit"
            | "ad-wrapper"
            | "ad-container"
            | "story-settings"
            | "text-settings"
            | "font-settings"
            | "reader-settings"
            | "story-tags"
            | "article-tags"
            | "tag-list"
            | "comments"
            | "comments-area"
            | "comments-container"
            | "comment-list"
            | "commentlist"
            | "comment-respond"
            | "comment-body"
            | "comment-content"
            | "comment-meta"
            | "comment-thread"
            | "comment-wrapper"
            | "comment-section"
            | "mr-comments"
            | "respond"
            | "disqus_thread"
            | "wp-block-comments"
            | "post-header"
            | "publication-header"
            | "author-head"
            | "subscribe-widget"
            | "subscription-widget-wrap"
            | "post-ufi"
            | "facepile"
            | "like-button-container"
            | "share-dialog"
            | "navbar-wrapper"
            | "main-menu"
            | "site-nav"
            | "primary-nav"
            | "top-nav"
            | "main-nav"
            | "sub-menu"
            | "menu-item"
            | "post-meta"
            | "entry-meta"
            | "article-meta"
            | "byline"
            | "author-card"
            | "author-bio"
            | "author-box"
            | "share-buttons"
            | "social-links"
            | "post-tags"
            | "tag-cloud"
            | "related-articles"
            | "read-more"
            | "read-next"
            | "widget"
            | "cta-banner"
            | "promo-banner"
            | "newsletter-box"
            | "skip-link"
            | "search-form"
            | "post-navigation"
            | "page-header"
            | "entry-header"
            | "lightbox"
            | "pswp"
            | "modal"
            | "elementor-location-footer"
            | "widget_categories"
            | "categories-widget"
            | "related-products"
            | "article-actions"
            | "share-dropdown"
            | "print-button"
            | "download-pdf"
            | "colophon"
            | "footer-widgets"
            | "page-footer"
    )
}

fn should_skip_element(el: &scraper::node::Element) -> bool {
    let tag = el.name();
    if matches!(
        tag,
        "script"
            | "style"
            | "noscript"
            | "nav"
            | "header"
            | "footer"
            | "aside"
            | "form"
            | "button"
            | "menu"
            | "svg"
            | "template"
            | "dialog"
            | "select"
            | "option"
            | "input"
            | "textarea"
    ) {
        return true;
    }
    if el.attr("hidden").is_some() {
        return true;
    }
    if let Some(style) = el.attr("style") {
        let s = style.replace(' ', "").to_ascii_lowercase();
        if s.contains("display:none") || s.contains("visibility:hidden") {
            return true;
        }
    }
    if el.attr("aria-hidden").map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false) {
        return true;
    }
    if let Some(role) = el.attr("role") {
        let r = role.trim().to_ascii_lowercase();
        if matches!(r.as_str(), "navigation" | "banner" | "contentinfo" | "complementary" | "search" | "dialog") {
            return true;
        }
    }
    if matches!(tag, "article" | "main") {
        return false;
    }
    if el
        .attr("data-elementor-type")
        .map(|v| v.eq_ignore_ascii_case("footer"))
        .unwrap_or(false)
    {
        return true;
    }
    for attr_name in ["class", "id"] {
        if let Some(val) = el.attr(attr_name) {
            for tok in val.split_whitespace() {
                let lower = tok.to_ascii_lowercase();
                if is_boilerplate_token(&lower)
                    || lower.contains("lightbox")
                    || lower.contains("subscribe-widget")
                    || lower.contains("post-ufi")
                    || lower.contains("comment-section")
                    || lower.contains("related-products")
                    || lower.contains("share-button")
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Serializes an element's inner HTML while omitting boilerplate subtrees (`nav`, `header`,
/// `footer`, `aside`, `menu`, `aria-hidden="true"`, `.sidebar`, `.newsletter`, etc.).
fn serialize_filtered_inner_html(node: NodeRef<'_, Node>, out: &mut String) {
    for child in node.children() {
        match child.value() {
            Node::Text(t) => {
                for ch in t.text.chars() {
                    match ch {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        _ => out.push(ch),
                    }
                }
            }
            Node::Element(el) => {
                if should_skip_element(el) {
                    continue;
                }
                let tag = el.name();
                out.push('<');
                out.push_str(tag);
                for (name, val) in el.attrs() {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    for ch in val.chars() {
                        match ch {
                            '&' => out.push_str("&amp;"),
                            '"' => out.push_str("&quot;"),
                            '<' => out.push_str("&lt;"),
                            '>' => out.push_str("&gt;"),
                            _ => out.push(ch),
                        }
                    }
                    out.push('"');
                }
                out.push('>');
                if !matches!(tag, "img" | "br" | "hr" | "meta" | "link" | "source" | "wbr") {
                    serialize_filtered_inner_html(child, out);
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            }
            _ => {}
        }
    }
}

fn score_element(el: &ElementRef<'_>) -> i64 {
    let tag = el.value().name();
    let class_id = format!(
        "{} {}",
        el.value().attr("class").unwrap_or(""),
        el.value().attr("id").unwrap_or("")
    )
    .to_ascii_lowercase();

    if should_skip_element(el.value()) {
        return -500;
    }

    let mut score: i64 = match tag {
        "article" => 90,
        "main" => 65,
        "section" => 15,
        "body" => -150,
        _ => 0,
    };

    for pos in [
        "article-body",
        "article_body",
        "post-content",
        "entry-content",
        "article-content",
        "story-body",
        "post-body",
        "available-content",
        "body-content",
        "prose",
        "markdown",
    ] {
        if class_id.contains(pos) {
            score += 130;
        }
    }
    if el
        .value()
        .attr("itemprop")
        .map(|v| v.eq_ignore_ascii_case("articlebody"))
        .unwrap_or(false)
    {
        score += 140;
    }
    if el.value().attr("id").map(|v| v.eq_ignore_ascii_case("body")).unwrap_or(false) {
        score += 135;
    }
    for neg in ["sidebar", "comment", "footer", "nav", "menu", "cookie", "banner", "promo", "related", "masthead"] {
        if class_id.contains(neg) {
            score -= 80;
        }
    }

    // Penalize outer page wrappers that enclose site navigation / headers / footers or an <article>
    let chrome_count = el.select(&SEL_CHROME).count() as i64;
    score -= chrome_count * 70;
    if tag != "article" && el.select(&SEL_ARTICLE).next().is_some() {
        let article_count = el.select(&SEL_ARTICLE).count() as i64;
        score -= 220 + (article_count * 80);
    }
    if class_id.contains("available-content") || (class_id.contains("body") && class_id.contains("markup")) {
        score += 180;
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

    // Prevent short teaser cards (<article> with 1-2 sentences) from outscoring the full article body
    if total_text_len < 200 {
        score -= 140;
    }

    let link_density_pct = (link_text_len * 100) / total_text_len;
    if link_density_pct > 40 {
        score -= (link_density_pct as i64) * 3;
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
            if should_skip_element(el) {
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
                "figcaption" => {
                    let txt = collect_inline_text(node);
                    if !txt.is_empty() {
                        // Deduplicate exact repeated caption text (e.g. Ars Technica dual mobile/desktop caption divs)
                        let words: Vec<&str> = txt.split_whitespace().collect();
                        let deduped = if words.len() >= 6 && words.len().is_multiple_of(2) {
                            let half = words.len() / 2;
                            if words[..half] == words[half..] {
                                words[..half].join(" ")
                            } else {
                                words.join(" ")
                            }
                        } else {
                            words.join(" ")
                        };
                        out.push_str(&format!("\n\n{}\n\n", deduped));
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
                "div" => {
                    // Emit paragraph boundaries around leaf-like caption/credit divs so consecutive
                    // duplicate captions (e.g. Ars Technica galleries) are separated for deduplication.
                    let has_block_child = node.children().any(|c| {
                        matches!(
                            c.value(),
                            Node::Element(cel)
                                if matches!(
                                    cel.name(),
                                    "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "table" | "pre" | "blockquote" | "div" | "figure"
                                )
                        )
                    });
                    if !inline_mode && !has_block_child {
                        let txt = collect_inline_text(node);
                        if !txt.is_empty() {
                            out.push_str("\n\n");
                            out.push_str(&txt);
                            out.push_str("\n\n");
                        }
                    } else {
                        for child in node.children() {
                            render_node_to_md(child, out, inline_mode);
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

    if let Some(comic) = extract_xkcd_comic_from_doc(&doc, page_url) {
        return Some(comic);
    }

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
        "article, main, [role=\"main\"], [itemprop=\"articleBody\"], #body, .article_body, .post-content, .article-body, .entry-content, .article-content, .story-body, .available-content, .post-body, div, section, body",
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

    let winning_el = best_el?;
    let mut winning_raw_html = String::with_capacity(4096);
    serialize_filtered_inner_html(*winning_el, &mut winning_raw_html);
    let content_html = crate::cleaner::clean_article_html_with_context(&winning_raw_html, Some(&title), page_url);
    let content_markdown = html_to_gfm_markdown(&content_html);

    if is_challenge_or_captcha(&title, &content_markdown)
        || is_comments_only_content(&content_html)
        || is_comments_only_content(&content_markdown)
        || is_footer_or_sidebar_only(&content_markdown)
    {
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

fn escape_html_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Lightweight Markdown-to-HTML converter for Jina Reader fallback output.
/// Converts headings, paragraphs, unordered/ordered list items, blockquotes, and inline links/bold.
pub fn markdown_to_simple_html(md: &str) -> String {
    let re_link = Regex::new(r#"\[([^\]]+)\]\((https?://[^)\s]+)(?:\s+"[^"]*")?\)"#).unwrap();
    let mut out = String::with_capacity(md.len() + 256);

    for raw_block in md.split("\n\n") {
        let block = raw_block.trim();
        if block.is_empty() {
            continue;
        }
        let render_inline = |line: &str| -> String {
            let escaped = escape_html_text(line);
            re_link
                .replace_all(&escaped, r#"<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>"#)
                .into_owned()
        };

        if let Some(rest) = block.strip_prefix("### ") {
            out.push_str(&format!("<h3>{}</h3>\n", render_inline(rest)));
        } else if let Some(rest) = block.strip_prefix("## ") {
            out.push_str(&format!("<h2>{}</h2>\n", render_inline(rest)));
        } else if let Some(rest) = block.strip_prefix("# ") {
            out.push_str(&format!("<h1>{}</h1>\n", render_inline(rest)));
        } else if let Some(rest) = block.strip_prefix("> ") {
            out.push_str(&format!("<blockquote><p>{}</p></blockquote>\n", render_inline(rest)));
        } else if block.lines().all(|l| {
            let t = l.trim();
            t.starts_with("- ") || t.starts_with("* ")
        }) {
            out.push_str("<ul>\n");
            for l in block.lines() {
                let t = l.trim();
                let item = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).unwrap_or(t);
                out.push_str(&format!("<li>{}</li>\n", render_inline(item)));
            }
            out.push_str("</ul>\n");
        } else {
            let joined = block.lines().map(str::trim).collect::<Vec<_>>().join(" ");
            out.push_str(&format!("<p>{}</p>\n", render_inline(&joined)));
        }
    }
    clean_article_html(&out)
}

/// Fetches and extracts an article via direct browser-profile HTTP first, then falls back to
/// Jina Reader (`https://r.jina.ai/{url}`) when blocked by Cloudflare/403/429/503, returning
/// insufficient text (< 250 chars), or containing truncation markers.
/// Always validates the original URL against SSRF rules first.
pub async fn fetch_and_extract_article(url: &str) -> Option<ExtractedArticle> {
    if validate_safe_url(url).is_err() {
        return None;
    }

    // Request single-page view on multi-page Ars Technica articles
    let fetch_url = if url.contains("arstechnica.com/") && !url.contains("view=all") {
        if url.contains('?') {
            format!("{url}&view=all")
        } else {
            format!("{url}?view=all")
        }
    } else {
        url.to_string()
    };

    let mut direct_ext: Option<ExtractedArticle> = None;
    if let Ok(resp) = safe_fetch_article(&fetch_url, 5, Duration::from_secs(15)).await {
        if (200..300).contains(&resp.status) {
            let html = String::from_utf8_lossy(&resp.body);
            if let Some(ext) = extract_from_html(&html, Some(&resp.final_url)) {
                if ext.site_name.as_deref() == Some("xkcd") {
                    return Some(ext);
                }
                let lower = ext.content_markdown.to_ascii_lowercase();
                let looks_truncated = ext.content_markdown.chars().count() < 250
                    || lower.contains("continue reading")
                    || lower.contains("read full article")
                    || lower.contains("appeared first on");
                if !looks_truncated {
                    return Some(ext);
                }
                direct_ext = Some(ext);
            }
        }
    }

    // Fallback to Jina Reader proxy for Cloudflare/JS-stub origins (e.g. Marginal Revolution, MalwareTech)
    let jina_url = format!("https://r.jina.ai/{fetch_url}");
    if let Ok(resp) = safe_fetch(&jina_url, None, 3, Duration::from_secs(20)).await {
        if (200..300).contains(&resp.status) {
            let raw_md = String::from_utf8_lossy(&resp.body);
            let title = raw_md
                .lines()
                .find_map(|l| l.strip_prefix("Title:"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let cleaned_md = clean_article_markdown(&raw_md);
            let is_comments_only = is_comments_only_content(&cleaned_md);
            if cleaned_md.chars().count() >= 120
                && !is_comments_only
                && !is_challenge_or_captcha(&title, &cleaned_md)
            {
                let direct_len = direct_ext
                    .as_ref()
                    .map(|e| e.content_markdown.chars().count())
                    .unwrap_or(0);
                if cleaned_md.chars().count() > direct_len {
                    let html = markdown_to_simple_html(&cleaned_md);
                    return Some(ExtractedArticle {
                        title: if title.is_empty() {
                            url.to_string()
                        } else {
                            title
                        },
                        byline: None,
                        excerpt: None,
                        content_html: html,
                        content_markdown: cleaned_md,
                        site_name: None,
                        published_time: None,
                        canonical_url: Some(clean_url(url)),
                        video_id: None,
                    });
                }
            }
        }
    }

    direct_ext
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

    #[test]
    fn markdown_to_simple_html_preserves_links_and_headings() {
        let md = "## Overview\n\nRead the [full report](https://example.com/report) for details.\n\n- Item one\n- Item two";
        let html = markdown_to_simple_html(md);
        assert!(html.contains("<h2>Overview</h2>"));
        assert!(html.contains(r#"href="https://example.com/report""#));
        assert!(html.contains(r#"target="_blank""#));
        assert!(html.contains(r#"rel="noopener noreferrer""#));
        assert!(html.contains(">full report</a>"));
        assert!(html.contains("<li>Item one</li>"));
    }

    #[test]
    fn excludes_comment_containers_before_scoring() {
        let html = r#"<html><head><title>Tuesday assorted links</title></head><body>
          <article>
            <p>1. <a href="https://example.com/one">A genuinely interesting research paper on economics and technology policy.</a></p>
            <p>2. <a href="https://example.com/two">Another thoughtful link post item with enough prose to count as real content.</a></p>
          </article>
          <div class="comments-area">
            <h2>Comments</h2>
            <p>luzh: Long rant comment thread that should never outscore the actual post. Long rant comment thread that should never outscore the actual post. Long rant comment thread that should never outscore the actual post.</p>
          </div>
        </body></html>"#;
        let art = extract_from_html(html, Some("https://marginalrevolution.com/post.html")).unwrap();
        assert!(art.content_html.contains("research paper on economics"));
        assert!(!art.content_html.contains("luzh"));
        assert!(!art.content_html.contains("Long rant comment thread"));
    }

    #[test]
    fn rejects_comments_only_html_and_converts_titled_markdown_links() {
        let comments_only = r#"<html><head><title>Monday assorted links</title></head><body><article><ul><li><a href="https://marginalrevolution.com/post.html#print">print</a></li></ul><h2>Comments</h2><p>Scott Sumner commented on bowling maps and bookstores.</p></article></body></html>"#;
        assert!(extract_from_html(comments_only, Some("https://marginalrevolution.com/post.html")).is_none());

        let md_titled = r#"Read the [titled link](https://example.com/post "Tooltip title") today."#;
        let html = markdown_to_simple_html(md_titled);
        assert!(html.contains(r#"href="https://example.com/post""#));
        assert!(html.contains(">titled link</a>"));
        assert!(!html.contains("Tooltip title"));
    }

    #[test]
    fn extracts_xkcd_comic_image_and_hover_caption() {
        let html = r#"<!DOCTYPE html><html><head><title>xkcd: Internet Friends</title></head><body>
          <div id="ctitle">Internet Friends</div>
          <div id="comic">
            <img src="//imgs.xkcd.com/comics/internet_friends.png" title="We met on a forum about ice sheets." alt="Internet Friends" />
          </div>
          <div id="bottom">RSS Feed - Atom Feed - Comics I enjoy: Three Word Phrase, SMBC</div>
        </body></html>"#;

        let art = extract_from_html(html, Some("https://xkcd.com/3000/")).expect("xkcd comic");
        assert_eq!(art.title, "Internet Friends");
        assert_eq!(art.site_name.as_deref(), Some("xkcd"));
        assert!(art.content_html.contains("https://imgs.xkcd.com/comics/internet_friends.png"));
        assert!(art.content_html.contains("<figcaption"));
        assert!(art.content_html.contains("We met on a forum about ice sheets."));
        assert!(!art.content_html.contains("Comics I enjoy"));
        assert!(art
            .content_markdown
            .contains("![Internet Friends](https://imgs.xkcd.com/comics/internet_friends.png)"));
        assert!(art
            .content_markdown
            .contains("> We met on a forum about ice sheets."));
    }

    #[test]
    fn excludes_elementor_footer_and_category_sidebar() {
        let html = r#"<html><head><title>Real Article</title></head><body>
          <article>
            <p>Substantive body paragraph explaining the photography workflow and camera settings in detail.</p>
          </article>
          <div class="elementor-location-footer">
            <p>contact@edinburghphotographyworkshop.com Privacy Notice Terms &amp; Conditions Tripadvisor FAQ</p>
          </div>
          <div class="widget_categories">
            <h3>CATEGORIES</h3>
            <p>Check Point Research Publications 489</p>
          </div>
          <div class="related-products">
            <p>Related Products widget noise</p>
          </div>
        </body></html>"#;

        let art = extract_from_html(html, Some("https://example.com/article")).expect("article");
        assert!(art.content_html.contains("Substantive body paragraph"));
        assert!(!art.content_html.contains("Tripadvisor"));
        assert!(!art.content_html.contains("Check Point Research Publications"));
        assert!(!art.content_html.contains("Related Products widget noise"));

        let footer_only = r#"<html><head><title>Has NYT banned Photoshop?</title></head><body>
          <article>
            <p>contact@edinburghphotographyworkshop.com Tel: 07977 035847 Privacy Notice Terms &amp; Conditions Tripadvisor FAQ</p>
          </article>
        </body></html>"#;
        assert!(extract_from_html(footer_only, Some("https://example.com/footer")).is_none());
    }
}
