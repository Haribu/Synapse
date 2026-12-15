use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashSet;
use url::Url;

static TRACKING_PARAMS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    HashSet::from([
        "utm_source",
        "utm_medium",
        "utm_campaign",
        "utm_term",
        "utm_content",
        "utm_id",
        "fbclid",
        "gclid",
        "mc_cid",
        "mc_eid",
        "igshid",
        "mkt_tok",
        "oly_anon_id",
        "oly_enc_id",
        "_hsenc",
        "_hsmi",
        "vero_id",
        "spm",
        "si",
    ])
});

static RE_STYLE_TAG: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<style\b[^>]*>.*?</style>").unwrap());
static RE_SCRIPT_TAG: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script>").unwrap());
static RE_MEDIA_CSS: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)@media\s+[^{]{1,200}\{(?:[^{}]*\{[^}]*\})*\s*\}").unwrap());
static RE_INLINE_RULE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\.[a-zA-Z_-][a-zA-Z0-9_-]*[\s>+~,:.\[\]=a-zA-Z0-9_-]{0,120}\{[a-zA-Z-]+\s*:[^}]{1,500}\}",
    )
    .unwrap()
});
static RE_KADENCE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\.(?:kadence-column|kt-inside-inner-col)[a-zA-Z0-9_-]*").unwrap());
static RE_REFERRER_LEAK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)(?:>\s*referrerpolicy=["'][^"']*["']|referrerpolicy=["']>\s*)"#).unwrap()
});
static RE_ENTITY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"&(#x[0-9a-fA-F]{1,6}|#\d{1,7}|[a-zA-Z]{2,10});").unwrap());
static RE_BULLET_PREFIX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(?:[*+-]|\d+\.)\s+").unwrap());
static RE_HTML_TAG_ANY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<[a-z][^>]*>").unwrap());
static RE_JINA_HEADERS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^(?:Title|URL Source|Published Time|Markdown Content):\s*.*$\n?").unwrap()
});
static RE_REG_AD_PREFIX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?im)^\s*REG\s+AD\s*").unwrap());
static RE_ARS_STORY_SETTINGS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)Story text\s+Size\s+Width[\s\S]{0,220}?(?:Learn more\]\([^)]+\)|Subscribers only)\s*").unwrap()
});
static RE_EXCESS_NEWLINES: Lazy<Regex> = Lazy::new(|| Regex::new(r"\n{3,}").unwrap());
static RE_EMPTY_OR_BAD_IFRAME: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<iframe\b[^>]*>.*?</iframe>").unwrap());
static RE_IFRAME_SRC: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)\bsrc\s*=\s*["']([^"']+)["']"#).unwrap());
static RE_DOUBLE_SEP_TABLE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:^|\n)\|\s*---\s*\|\s*\n\|\s*---\s*\|(?:\s*\n|$)").unwrap());
static RE_SEPARATOR_INNER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(?:---\s*\|\s*)*---$").unwrap());

/// Strips tracking query parameters (`utm_*`, `fbclid`, `gclid`, `mc_cid`, etc.) and `#utm_*` fragments
/// while preserving meaningful query parameters (`?v=` on YouTube, `?id=` on Hacker News, etc.).
pub fn clean_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return trimmed.to_string();
    };

    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .into_owned()
        .filter(|(k, _)| {
            let lower = k.to_ascii_lowercase();
            !lower.starts_with("utm_") && !TRACKING_PARAMS.contains(lower.as_str())
        })
        .collect();

    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(kept);
    }

    if let Some(frag) = parsed.fragment() {
        if frag.to_ascii_lowercase().starts_with("utm_") {
            parsed.set_fragment(None);
        }
    }

    parsed.to_string()
}

/// Decodes common named HTML entities and decimal/hex numeric character references.
pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    RE_ENTITY
        .replace_all(input, |caps: &regex::Captures| {
            let code = &caps[1];
            if let Some(hex_str) = code.strip_prefix("#x").or_else(|| code.strip_prefix("#X")) {
                if let Ok(cp) = u32::from_str_radix(hex_str, 16) {
                    if let Some(ch) = char::from_u32(cp) {
                        return ch.to_string();
                    }
                }
                return caps[0].to_string();
            }
            if let Some(dec_str) = code.strip_prefix('#') {
                if let Ok(cp) = dec_str.parse::<u32>() {
                    if let Some(ch) = char::from_u32(cp) {
                        return ch.to_string();
                    }
                }
                return caps[0].to_string();
            }
            match code {
                "amp" => "&".to_string(),
                "lt" => "<".to_string(),
                "gt" => ">".to_string(),
                "quot" => "\"".to_string(),
                "apos" => "'".to_string(),
                "nbsp" => " ".to_string(),
                "mdash" => "—".to_string(),
                "ndash" => "–".to_string(),
                "rsquo" => "’".to_string(),
                "lsquo" => "‘".to_string(),
                "ldquo" => "“".to_string(),
                "rdquo" => "”".to_string(),
                "hellip" => "…".to_string(),
                "copy" => "©".to_string(),
                "reg" => "®".to_string(),
                _ => caps[0].to_string(),
            }
        })
        .into_owned()
}

/// Strips inline `<style>`, `<script>`, `@media` rules, and WordPress `.kadence-column` CSS leaks.
pub fn strip_inline_css_and_scripts(raw: &str) -> String {
    let s1 = RE_STYLE_TAG.replace_all(raw, " ");
    let s2 = RE_SCRIPT_TAG.replace_all(&s1, " ");
    let s3 = RE_MEDIA_CSS.replace_all(&s2, " ");
    let s4 = RE_INLINE_RULE.replace_all(&s3, " ");
    RE_KADENCE.replace_all(&s4, " ").into_owned()
}

fn is_likely_csv_row(trimmed: &str) -> Option<Vec<String>> {
    if trimmed.is_empty()
        || (!trimmed.contains(',') && !trimmed.contains('\t'))
        || trimmed.starts_with('|')
        || trimmed.starts_with('#')
        || trimmed.starts_with('>')
        || trimmed.starts_with('!')
        || trimmed.starts_with('[')
        || RE_BULLET_PREFIX.is_match(trimmed)
        || trimmed.to_ascii_lowercase().contains("](http://")
        || trimmed.to_ascii_lowercase().contains("](https://")
        || RE_HTML_TAG_ANY.is_match(trimmed)
    {
        return None;
    }

    let delimiter = if trimmed.contains('\t') { '\t' } else { ',' };
    let cells: Vec<String> = trimmed
        .split(delimiter)
        .map(|c| c.trim().trim_matches('"').trim_matches('\'').trim().to_string())
        .collect();

    if delimiter == ',' && cells.len() < 3 {
        return None;
    }
    if cells.len() < 2 {
        return None;
    }
    if cells.iter().any(|c| {
        c.chars().count() > 60 || c.ends_with('.') || c.ends_with('!') || c.ends_with('?')
    }) {
        return None;
    }

    Some(cells)
}

/// Exact Rust port of Synapse v1.4.10 ISC-1 `convertCsvToMarkdownTable`:
/// transforms 3+ uniform CSV/TSV rows into GFM tables without corrupting comma-heavy prose or bullet lists.
pub fn convert_csv_to_markdown_table(text: &str) -> String {
    if text.is_empty() || (!text.contains(',') && !text.contains('\t')) {
        return text.to_string();
    }

    let mut result: Vec<String> = Vec::new();
    let mut csv_buffer: Vec<Vec<String>> = Vec::new();

    let flush_buffer = |buf: &mut Vec<Vec<String>>, out: &mut Vec<String>| {
        if buf.len() >= 3 {
            let header = &buf[0];
            let sep = vec!["---"; header.len()].join(" | ");
            out.push(String::new());
            out.push(format!("| {} |", header.join(" | ")));
            out.push(format!("| {} |", sep));
            for row in buf.iter().skip(1) {
                out.push(format!("| {} |", row.join(" | ")));
            }
            out.push(String::new());
        } else {
            for row in buf.iter() {
                out.push(row.join(", "));
            }
        }
        buf.clear();
    };

    for line in text.split('\n') {
        let trimmed = line.trim();
        if let Some(cells) = is_likely_csv_row(trimmed) {
            if csv_buffer.is_empty() || cells.len() == csv_buffer[0].len() {
                csv_buffer.push(cells);
                continue;
            }
        }
        if !csv_buffer.is_empty() {
            flush_buffer(&mut csv_buffer, &mut result);
        }
        result.push(line.to_string());
    }

    if !csv_buffer.is_empty() {
        flush_buffer(&mut csv_buffer, &mut result);
    }

    result.join("\n")
}

/// Repairs Markdown blocks previously corrupted by false-positive CSV-to-table conversion
/// (e.g., The Register / United Airlines `READ MORE` bullet list with comma dates).
pub fn repair_corrupted_markdown_tables(markdown: &str) -> String {
    if markdown.is_empty() || !markdown.contains('|') {
        return markdown.to_string();
    }

    let cleaned_seps = RE_DOUBLE_SEP_TABLE.replace_all(markdown, "\n");
    let lines: Vec<&str> = cleaned_seps.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;

    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with('|') && t.ends_with('|') {
            let mut block: Vec<&str> = Vec::new();
            while i < lines.len() {
                let bt = lines[i].trim();
                if bt.starts_with('|') && bt.ends_with('|') {
                    block.push(lines[i]);
                    i += 1;
                } else {
                    break;
                }
            }

            let all_empty_sep = block.iter().all(|r| {
                let inner = r.trim().trim_matches('|').trim();
                inner == "---"
            });
            let is_corrupted = all_empty_sep
                || block.iter().any(|row| {
                    row.contains("| * ")
                        || row.contains("|- ")
                        || row.contains("| - ")
                        || row.contains("| + ")
                        || row.contains("| #### ")
                        || (row.contains("](http") && row.contains(") |"))
                });

            if is_corrupted {
                for row in block {
                    let inner = row.trim().trim_start_matches('|').trim_end_matches('|').trim();
                    if RE_SEPARATOR_INNER.is_match(inner) {
                        continue;
                    }
                    let cells: Vec<&str> = inner
                        .split('|')
                        .map(|c| c.trim())
                        .filter(|c| !c.is_empty())
                        .collect();
                    if !cells.is_empty() {
                        out.push(cells.join(", "));
                    }
                }
            } else {
                for row in block {
                    out.push(row.to_string());
                }
            }
        } else {
            out.push(lines[i].to_string());
            i += 1;
        }
    }

    out.join("\n")
}

fn is_safe_youtube_embed(src: &str) -> bool {
    let lower = src.trim().to_ascii_lowercase();
    lower.starts_with("https://www.youtube.com/embed/")
        || lower.starts_with("https://youtube.com/embed/")
        || lower.starts_with("https://www.youtube-nocookie.com/embed/")
        || lower.starts_with("https://youtube-nocookie.com/embed/")
}

/// Sanitizes article HTML without JSDOM using Mozilla Servo's `ammonia`,
/// preserving semantic elements, tables, code blocks, images, and YouTube embed `<iframe>`s
/// while stripping XSS vectors and `> referrerpolicy=` leaks.
pub fn clean_article_html(raw_html: &str) -> String {
    if raw_html.trim().is_empty() {
        return String::new();
    }
    let precleaned = RE_REFERRER_LEAK.replace_all(raw_html, "");
    let chrome_tags = [
        "nav", "header", "footer", "aside", "menu", "form", "button", "select", "option",
        "textarea", "input", "noscript", "svg", "template", "dialog",
    ];
    let mut builder = ammonia::Builder::default();
    builder
        .rm_tags(chrome_tags)
        .add_clean_content_tags(chrome_tags)
        .add_tags(["figure", "figcaption", "iframe"])
        .add_tag_attributes("iframe", ["src", "width", "height", "title"])
        .add_tag_attributes("code", ["class"])
        .add_tag_attributes("pre", ["class"])
        .add_tag_attributes("img", ["src", "alt", "title", "width", "height"])
        .attribute_filter(|element, attribute, value| {
            if element == "iframe" && attribute == "src" {
                if is_safe_youtube_embed(value) {
                    return Some(value.into());
                }
                return None;
            }
            Some(value.into())
        });

    let sanitized = builder.clean(&precleaned).to_string();
    // Drop any `<iframe>...</iframe>` whose `src` was stripped (even when width/height/title remain)
    let without_bad_iframes = RE_EMPTY_OR_BAD_IFRAME.replace_all(&sanitized, |caps: &regex::Captures| {
        let tag = &caps[0];
        if let Some(src_cap) = RE_IFRAME_SRC.captures(tag) {
            if is_safe_youtube_embed(&src_cap[1]) {
                return tag.to_string();
            }
        }
        String::new()
    });
    without_bad_iframes.trim().to_string()
}

fn normalize_block_key(block: &str) -> String {
    block
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn deduplicate_exact_halves(block: &str) -> String {
    let words: Vec<&str> = block.split_whitespace().collect();
    if words.len() < 10 {
        return block.to_string();
    }
    for start in 0..words.len() {
        let rem = words.len() - start;
        if rem >= 10 && rem.is_multiple_of(2) {
            let half = rem / 2;
            if words[start..start + half]
                .iter()
                .zip(words[start + half..].iter())
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
            {
                return words[..start + half].join(" ");
            }
        }
    }
    block.to_string()
}

/// Deduplicates consecutive identical paragraphs or 2-3 block caption+credit runs
/// (e.g., Ars Technica responsive caption duplication: "Caption... Credit: Author" repeated).
pub fn deduplicate_consecutive_blocks(markdown: &str) -> String {
    let blocks: Vec<String> = markdown
        .split("\n\n")
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(deduplicate_exact_halves)
        .collect();
    if blocks.len() < 2 {
        return blocks.join("\n\n");
    }

    let mut out: Vec<String> = Vec::with_capacity(blocks.len());
    let mut seen_captions: HashSet<String> = HashSet::new();
    let mut i = 0;
    while i < blocks.len() {
        let norm_single = normalize_block_key(&blocks[i]);
        // Skip block if the immediately preceding block already ends with this exact text
        // (e.g. Ars Technica `<figure>` rendering image+caption followed by `<figcaption>` with same caption)
        if norm_single.len() >= 25 {
            if let Some(prev) = out.last() {
                if normalize_block_key(prev).ends_with(&norm_single) {
                    i += 1;
                    continue;
                }
            }
        }
        // Drop repeated Credit / caption lines that appear twice (e.g. Ars Technica responsive captions)
        if norm_single.len() >= 25
            && (norm_single.contains("credit:")
                || (i + 1 < blocks.len() && normalize_block_key(&blocks[i + 1]).starts_with("credit:")))
            && !seen_captions.insert(norm_single.clone())
        {
            i += 1;
            // Also skip its immediately following duplicate "Credit: ..." line(s)
            if i < blocks.len() && normalize_block_key(&blocks[i]).starts_with("credit:") {
                i += 1;
                if i < blocks.len() && blocks[i].len() < 40 && !blocks[i].contains('.') {
                    i += 1;
                }
            }
            continue;
        }

        // Check if current block(s) repeat the immediately preceding block(s) (window 1..=3)
        let mut skipped = false;
        for win in (1..=3).rev() {
            if out.len() >= win && i + win <= blocks.len() {
                let prev_key = normalize_block_key(&out[out.len() - win..].join(" "));
                let curr_key = normalize_block_key(&blocks[i..i + win].join(" "));
                if !prev_key.is_empty() && prev_key == curr_key {
                    i += win;
                    skipped = true;
                    break;
                }
            }
        }
        if !skipped {
            // Also catch split-block repeats where e.g. ["Caption", "Credit: Author"] is followed by
            // ["Caption", "Credit:", "Author"] (2 blocks matching 3 blocks when joined)
            if out.len() >= 2 && i + 3 <= blocks.len() {
                let prev2 = normalize_block_key(&out[out.len() - 2..].join(" "));
                let next3 = normalize_block_key(&blocks[i..i + 3].join(" "));
                if !prev2.is_empty() && prev2 == next3 {
                    i += 3;
                    continue;
                }
            }
            if out.len() >= 3 && i + 2 <= blocks.len() {
                let prev3 = normalize_block_key(&out[out.len() - 3..].join(" "));
                let next2 = normalize_block_key(&blocks[i..i + 2].join(" "));
                if !prev3.is_empty() && prev3 == next2 {
                    i += 2;
                    continue;
                }
            }
            out.push(blocks[i].clone());
            i += 1;
        }
    }

    out.join("\n\n")
}

/// Cleans article Markdown, repairing corrupted CSV tables, converting genuine CSV blocks,
/// stripping Jina Reader metadata headers and trailing promo blocks, deduplicating repeated captions,
/// and normalizing whitespace.
pub fn clean_article_markdown(raw_md: &str) -> String {
    if raw_md.trim().is_empty() {
        return String::new();
    }
    let repaired = repair_corrupted_markdown_tables(raw_md);
    let with_tables = convert_csv_to_markdown_table(&repaired);
    let stripped = RE_JINA_HEADERS.replace_all(&with_tables, "");
    let without_reg_ad = RE_REG_AD_PREFIX.replace_all(&stripped, "");
    let without_ars_ctrl = RE_ARS_STORY_SETTINGS.replace_all(&without_reg_ad, "");
    let collapsed = RE_EXCESS_NEWLINES.replace_all(without_ars_ctrl.trim(), "\n\n");
    let without_front_matter = strip_leading_front_matter_noise(&collapsed);
    deduplicate_consecutive_blocks(&without_front_matter)
}

/// Strips common leading site/newsletter chrome reported via Synapse Feedback:
/// - Wix / doc-site leading "top of page" / "Search" lines
/// - Repeated "DOWNLOAD THE FULL REPORT" CTA banners & report cover headers
/// - Substack publication masthead + avatar + leading "(Sponsored)" blocks
fn strip_leading_front_matter_noise(md: &str) -> String {
    let mut blocks: Vec<&str> = md
        .split("\n\n")
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .collect();

    // 1. Strip leading short navigation/CTA chrome blocks ("top of page", "Search", "DOWNLOAD THE FULL REPORT", avatar images)
    while let Some(&first) = blocks.first() {
        let lower = first.to_ascii_lowercase();
        let is_nav_chrome = lower == "top of page"
            || lower == "search"
            || lower == "download the full report"
            || (lower.contains("download the full report") && first.len() < 160)
            || (lower.contains("'s avatar") && first.len() < 260)
            || (lower.starts_with("cybersecurity monthly market review") && first.len() < 140)
            || (lower.starts_with("# [") && lower.contains("newsletter](") && first.len() < 160)
            || (lower.starts_with("[![") && lower.contains("newsletter") && first.len() < 320);
        if is_nav_chrome {
            blocks.remove(0);
        } else {
            break;
        }
    }

    // 2. Strip leading Substack/newsletter "(Sponsored)" promo block if it appears in the first 6 blocks
    if let Some(sp_idx) = blocks
        .iter()
        .take(6)
        .position(|b| b.to_ascii_lowercase().contains("(sponsored)"))
    {
        // Drop from sp_idx through the next short CTA ("Read all ...", "Learn more", "Try ...") or up to 8 promo blocks
        let mut end_idx = sp_idx + 1;
        while end_idx < blocks.len() && end_idx <= sp_idx + 8 {
            let b = blocks[end_idx];
            let lower = b.to_ascii_lowercase();
            // Stop before a real markdown heading or major section divider
            if b.starts_with("# ") || b.starts_with("## ") || b == "---" {
                break;
            }
            end_idx += 1;
            if lower.starts_with("read all ")
                || lower.starts_with("[read ")
                || lower.starts_with("learn more")
                || lower.starts_with("[learn more")
                || lower.starts_with("try ")
                || lower.starts_with("get started")
            {
                break;
            }
        }
        blocks.drain(sp_idx..end_idx);
    }

    // 3. Drop any remaining standalone "DOWNLOAD THE FULL REPORT" CTA lines anywhere in the first 6 blocks
    let mut cleaned = Vec::with_capacity(blocks.len());
    for (idx, b) in blocks.into_iter().enumerate() {
        let lower = b.to_ascii_lowercase();
        if idx < 6
            && (lower == "download the full report"
                || (lower.contains("download the full report") && b.len() < 160)
                || lower == "top of page"
                || lower == "search")
        {
            continue;
        }
        cleaned.push(b);
    }

    cleaned.join("\n\n")
}

pub fn is_generic_title(title: &str) -> bool {
    let norm = title.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "" | "read more" | "read article" | "untitled" | "home" | "index" | "link" | "click here"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tracking_params_and_preserves_meaningful_params() {
        assert_eq!(
            clean_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ&utm_source=newsletter&fbclid=abc"),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            clean_url("https://news.ycombinator.com/item?id=42000000&utm_medium=rss#utm_content=top"),
            "https://news.ycombinator.com/item?id=42000000"
        );
    }

    #[test]
    fn decodes_named_and_numeric_entities() {
        assert_eq!(
            decode_html_entities("Systems &amp; Security &mdash; &#39;Rust&#39; &#x2713;"),
            "Systems & Security — 'Rust' ✓"
        );
    }

    #[test]
    fn united_airlines_register_comma_bullets_never_become_csv_table() {
        let bullets = [
            "* Airlines warn 2,000 passengers after check-in glitch, September 10, 2026",
            "* Kernel maintainers ratify Rust netdev abstractions, September 7, 2026",
            "* SQLite WAL tuning for concurrent single-node readers, August 18, 2026",
        ]
        .join("\n");
        let out = convert_csv_to_markdown_table(&bullets);
        assert!(!out.contains("| --- |"));
        assert!(out.contains("* Airlines warn 2,000 passengers"));
    }

    #[test]
    fn repairs_already_corrupted_bullet_table_and_converts_genuine_csv() {
        let corrupted = "| * Story one | September 10 | 2026 |\n| --- | --- | --- |\n| * Story two | September 7 | 2026 |";
        let fixed = repair_corrupted_markdown_tables(corrupted);
        assert!(!fixed.contains("| --- |"));
        assert!(fixed.contains("* Story one, September 10, 2026"));

        let real_csv = "Metric,Node JSDOM,Rust Native\nRAM,330.8 MiB,11.2 MiB\nLatency,13.8 ms,0.4 ms";
        let gfm = convert_csv_to_markdown_table(real_csv);
        assert!(gfm.contains("| Metric | Node JSDOM | Rust Native |"));
        assert!(gfm.contains("| --- | --- | --- |"));
    }

    #[test]
    fn ammonia_strips_xss_and_evil_iframes_while_keeping_youtube_embeds() {
        let dirty = r#"<p onclick="evil()">Hello</p><script>alert(1)</script><iframe src="https://evil.example/frame"></iframe><iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe>"#;
        let clean = clean_article_html(dirty);
        assert!(!clean.contains("script"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("evil.example"));
        assert!(clean.contains("https://www.youtube.com/embed/dQw4w9WgXcQ"));
    }

    #[test]
    fn strips_menus_nav_chrome_attributed_bad_iframes_and_duplicate_captions() {
        let dirty = r#"
            <header class="site-header"><a href="/">Home</a><a href="/news">News</a></header>
            <nav class="menu"><ul><li><a href="/security">Security</a></li></ul></nav>
            <p>Actual article body paragraph.</p>
            <iframe width="100%" height="420" title="Ad Frame" src="https://ads.example.com/banner"></iframe>
            <footer>Copyright 2026</footer>
        "#;
        let clean = clean_article_html(dirty);
        assert!(clean.contains("Actual article body paragraph."));
        assert!(!clean.contains("Home"));
        assert!(!clean.contains("Security"));
        assert!(!clean.contains("Copyright"));
        assert!(!clean.contains("<iframe"));

        let dup_md = "Rivian’s UI is legible and easy to operate.\n\nCredit: Jonathan Gitlin\n\nRivian’s UI is legible and easy to operate.\n\nCredit:\n\nJonathan Gitlin\n\nNext paragraph.";
        let deduped = clean_article_markdown(dup_md);
        assert_eq!(deduped.matches("Rivian’s UI is legible").count(), 1);
        assert!(deduped.contains("Next paragraph."));
    }
}
