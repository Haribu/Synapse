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
static RE_REG_AD_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<(?:p|div|span)\b[^>]*>\s*REG\s+AD\s*</(?:p|div|span)>"#).unwrap()
});
static RE_MEDIUM_IMG_CAPTION_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<(?:p|div|span|figcaption)\b[^>]*>\s*Press\s+enter\s+or\s+click\s+to\s+view\s+image\s+in\s+full\s+size\s*</(?:p|div|span|figcaption)>"#).unwrap()
});
static RE_LEADING_TITLE_H12_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<h[12]\b[^>]*>([\s\S]{1,400}?)</h[12]>"#).unwrap()
});
static RE_MR_SUB_THANKYOU_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*>\s*Thank-you!\s+You['’]ve\s+been\s+successfully\s+added\s+to\s+the\s+Marginal\s+Revolution\s+email\s+subscription\s+list\.[\s\S]{0,300}?</p>"#).unwrap()
});
static RE_ARS_COMMENTS_LINK_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["'][^"']*#comments["'][^>]*>\s*\d+\s+Comments?\s*</a>"#).unwrap()
});
static RE_FA_NEW_ISSUE_BANNER_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*>\s*New\s+Issue\s+Out\s*</p>[\s\S]{0,800}?Read\s+Now\s*</a>"#).unwrap()
});
static RE_REG_DUP_AUTHOR_DIV_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<div\b[^>]*>\s*<span\b[^>]*>[^<]{2,50}</span>\s*<a\b[^>]*href\s*=\s*["']https?://(?:www\.)?theregister\.com/author/[^"']*["'][^>]*>[\s\S]{0,250}?</a>(?:\s*<span\b[^>]*>[^<]{2,80}</span>)?\s*</div>"#).unwrap()
});
static RE_LEADING_SPONSORED_P_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*>\s*(?:<a\b[^>]*>\s*)?(?:<strong\b[^>]*>\s*)?(?:Presently\s+sponsored\s+by|Sponsored\s+by|Brought\s+to\s+you\s+by):?[\s\S]{0,450}?</p>"#).unwrap()
});
static RE_UNIT42_CLOCK_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<span\b[^>]*>\s*<img\b[^>]*icon-clock\.svg[^>]*>[\s\S]{0,200}?min\s+read\s*</span>"#).unwrap()
});
static RE_UNIT42_RELATED_PRODUCTS_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<span\b[^>]*>\s*Related\s+Products\s*</span>\s*<div\b[^>]*>[\s\S]{0,1200}?unit42\.paloaltonetworks\.com/product-category/[\s\S]{0,1200}?</div>"#).unwrap()
});
static RE_ATLANTIC_ON_UL_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<ul\b[^>]*>\s*<li\b[^>]*>\s*\[x\]\s*On\s*</li>\s*</ul>"#).unwrap()
});
static RE_ETHYCA_P_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*>\s*<a\b[^>]*ethyca\.com[^>]*>[\s\S]{0,120}?</a>\s*</p>"#).unwrap()
});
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
static RE_EXTERNAL_ANCHOR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)<a\b([^>]*\bhref\s*=\s*["']https?://[^"']+["'][^>]*)>"#).unwrap());
static RE_HAS_TARGET: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\btarget\s*=").unwrap());
static RE_HAS_REL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\brel\s*=").unwrap());
static RE_VENDOR_SIGNIN_LI: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<ul\b[^>]*>\s*<li\b[^>]*>\s*<a\b[^>]*>\s*(?:sign\s*in|log\s*in)\s*</a>\s*</li>\s*</ul>"#).unwrap()
});
static RE_VENDOR_SIGNIN_LINK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["'][^"']*(?:/login|/signin|/sign-in)[^"']*["'][^>]*>\s*(?:sign\s*in|log\s*in)\s*</a>"#).unwrap()
});
static RE_VENDOR_DEMO_LINK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["'][^"']*/demo(?:\?[^"']*|#[^"']*)?["'][^>]*>\s*(?:<span[^>]*>\s*)*(?:get|book|request|schedule)\s+a\s+demo(?:\s*</span>)*\s*</a>"#).unwrap()
});
static RE_VENDOR_READY_CTA: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<h[1-6]\b[^>]*>\s*ready\s+to\s+see\s+[^<]{1,60}\s+in\s+action\??\s*</h[1-6]>(?:\s*<a\b[^>]*>[\s\S]{0,200}?demo[\s\S]{0,100}?</a>)*"#).unwrap()
});
static RE_MD_VENDOR_SIGNIN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*(?:[-*][ \t]+)?\[(?:sign\s*in|log\s*in)\]\([^)\n]+\)[ \t]*$\n?").unwrap()
});
static RE_MD_VENDOR_DEMO: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*(?:(?:[-*][ \t]+)?\[(?:get|book|request|schedule)\s+a\s+demo\]\([^)\n]*/demo[^)\n]*\)[ \t]*)+$\n?").unwrap()
});
static RE_MD_VENDOR_READY_CTA: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*#{1,6}[ \t]+ready\s+to\s+see\s+[^\n]{1,60}\s+in\s+action\??[ \t]*$\n?").unwrap()
});
static RE_IMAGE_PROXY_SRC: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)\bsrc\s*=\s*["']/_image\?href=([^"'&]+)(?:&[^"']*)?["']"#).unwrap()
});
static RE_RELATIVE_IMG_SRC: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)\bsrc\s*=\s*["'](/[^/"'][^"']*)["']"#).unwrap()
});
static RE_LEADING_MEDIUM_NAV_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)^(?:<div[^>]*>\s*)*<a\b[^>]*href\s*=\s*["']/sitemap/sitemap\.xml["'][^>]*>.*?</a>[\s\S]{0,1800}?<a\b[^>]*>[^<]*Write[^<]*</a>"#).unwrap()
});
static RE_LEADING_CP_FILTER_YEAR_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<h[1-6]\b[^>]*>\s*FILTER\s+BY\s+YEAR\s*</h[1-6]>(?:\s*</div>)*\s*<ul\b[^>]*>[\s\S]*?</ul>"#).unwrap()
});
static RE_LEADING_SECURELIST_AUTHORS_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*>\s*Authors\s*</p>\s*<ul\b[^>]*>[\s\S]{0,2500}?avatar_default_[\s\S]{0,1200}?</ul>"#).unwrap()
});
static RE_TRAILING_REG_TAGS_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)(?:<div\b[^>]*>\s*<span\b[^>]*>(?:\s*<a\b[^>]*href\s*=\s*["'][^"']*/tag/[^"']*["'][^>]*>[^<]{1,60}</a>)+\s*</span>\s*</div>|(?:\s*<a\b[^>]*href\s*=\s*["'][^"']*/tag/[^"']*["'][^>]*>[^<]{1,60}</a>)+)(\s*</article>)?\s*$"#).unwrap()
});
static RE_TAIL_CUT_PATTERNS: Lazy<Vec<Regex>> = Lazy::new(|| {
    vec![
        // Substack universal footers & CTAs
        Regex::new(r#"(?is)<h[1-6]\b[^>]*>\s*Discussion\s+about\s+this\s+post\s*</h[1-6]>"#).unwrap(),
        Regex::new(r#"(?is)<h[1-6]\b[^>]*>\s*Ready\s+for\s+more\??\s*</h[1-6]>"#).unwrap(),
        Regex::new(r#"(?is)Substack\s+is\s+the\s+home\s+for\s+writing"#).unwrap(),
        Regex::new(r#"(?is)Thanks\s+for\s+reading\s+[^<]{1,120}!\s*Subscribe\s+for\s+free"#).unwrap(),
        Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["']https://substack\.com[^"']*["'][^>]*>\s*Get\s+the\s+app"#).unwrap(),
        Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["']https://substack\.com/tos["'][^>]*>\s*Terms\s*</a>"#).unwrap(),
        Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["']https://substack\.com/signup\?[^"']*utm_content=footer[^"']*["'][^>]*>\s*Start\s+your\s+Substack\s*</a>"#).unwrap(),
        // Medium footer
        Regex::new(r#"(?is)<p>\s*Rules\s*</p>(?:\s*</a>)?[\s\S]{0,600}?policy\.medium\.com"#).unwrap(),
        Regex::new(r#"(?is)<a\b[^>]*>\s*<p>\s*(?:Help|Press)\s*</p>\s*</a>[\s\S]{0,1800}?policy\.medium\.com"#).unwrap(),
        Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["']https://policy\.medium\.com/medium-privacy-policy-[^"']*["']"#).unwrap(),
        // Marginal Revolution tail share/print lists
        Regex::new(r#"(?is)<ul\b[^>]*>\s*<li\b[^>]*>\s*<a\b[^>]*href\s*=\s*["']https?://(?:www\.)?facebook\.com/sharer[^"']*["'][^>]*>\s*Facebook\s*</a>"#).unwrap(),
        Regex::new(r#"(?is)<ul\b[^>]*>\s*<li\b[^>]*>\s*<a\b[^>]*href\s*=\s*["'][^"']*#print["'][^>]*>\s*print\s*</a>\s*</li>\s*</ul>\s*$"#).unwrap(),
        // Unit 42 Contact us / Under Attack? footer
        Regex::new(r#"(?is)<a\b[^>]*>\s*Contact\s+us\s*</a>[\s\S]{0,300}?unit42/contact-unit42"#).unwrap(),
        // Check Point Research subscribe form
        Regex::new(r#"(?is)<h[1-6]\b[^>]*>\s*SUBSCRIBE\s+TO\s+CYBER\s+INTELLIGENCE\s+REPORTS\s*</h[1-6]>"#).unwrap(),
        // The Atlantic copyright & reCAPTCHA footers
        Regex::new(r#"(?is)TheAtlantic\.com\s*©"#).unwrap(),
        Regex::new(r#"(?is)<p\b[^>]*>\s*This\s+site\s+is\s+protected\s+by\s+reCAPTCHA"#).unwrap(),
        // The DFIR Report copyright footer
        Regex::new(r#"(?is)©\s*202\d\s+The\s+DFIR\s+Report"#).unwrap(),
        // WordPress / Humanistic Systems subscribe CTA
        Regex::new(r#"(?is)Subscribe\s+to\s+get\s+the\s+latest\s+posts\s+sent\s+to\s+your\s+email"#).unwrap(),
        // VirusTotal / Blogger share bar
        Regex::new(r#"(?is)<span>\s*BlogThis!\s*</span>"#).unwrap(),
        // beehiiv / tl;dr sec badge
        Regex::new(r#"(?is)Powered\s+by\s+beehiiv"#).unwrap(),
        // Schneier blog metadata footer
        Regex::new(r#"(?is)Posted\s+on\s+[A-Z][a-z]+\s+\d{1,2},\s+\d{4}\s+at\s+\d{1,2}:\d{2}"#).unwrap(),
        // RAND Commentary Topics taxonomy list
        Regex::new(r#"(?is)<h2\b[^>]*>\s*Topics\s*</h2>\s*<ul\b[^>]*>\s*<li\b[^>]*>\s*<a\b[^>]*href\s*=\s*["']/topics/"#).unwrap(),
        // Nir and Far author bio card
        Regex::new(r#"(?is)Hi,\s*I[’']m\s+Nir\."#).unwrap(),
    ]
});
static RE_MULTI_ARTICLE_BLEED: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?is)</article>\s*<article\b"#).unwrap());
static RE_LEADING_SPONSORED_HEADING_HTML: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?is)<h[1-6]\b[^>]*>[\s\S]{0,450}?</h[1-6]>"#).unwrap());
static RE_ANCHOR_HREF: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)\bhref\s*=\s*["']([^"']+)["']"#).unwrap());
static RE_TRAILING_COMMENTS_HTML: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?is)<h[1-6]\b[^>]*>\s*comments\s*</h[1-6]>[\s\S]*$"#).unwrap());
static RE_MD_COMMENT_PERMALINK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?im)^[ \t]*\[#\]\([^)\n]*(?:commentID=|permalink to this comment)[^)\n]*\)[ \t]*$\n?"#).unwrap()
});
static RE_HTML_COMMENT_PERMALINK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*>\s*\[#\]\([^)]*(?:commentID=|permalink to this comment)[^)]*\)\s*</p>"#).unwrap()
});
static RE_PODCAST_BADGE_LINK_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<a\b([^>]+)>\s*(?:<picture[^>]*>[\s\S]{0,600}?</picture>|<img\b([^>]*)/?>)\s*</a>"#).unwrap()
});
static RE_PODCAST_BADGE_IMG_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<img\b([^>]*)>"#).unwrap()
});
static RE_EMPTY_WRAPPER_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<(?:p|figure)\b[^>]*>\s*</(?:p|figure)>"#).unwrap()
});
static RE_PODCAST_BADGE_ALT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:listen|watch(?:\s+and\s+listen)?|subscribe|download|follow)\s+(?:on|via|to|in)\s+(?:apple\s+podcasts?|spotify|youtube|rss|pocket\s+casts?|overcast|google\s+podcasts?|amazon\s+music|audible|castbox|stitcher|soundcloud|itunes)\b").unwrap()
});
static RE_PODCAST_BADGE_SRC: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:apple[-_]?podcasts?|listen[-_]?on[-_]?(?:apple|spotify|youtube|google|pocket|overcast)|download[-_]?via[-_]?rss|rss[-_]?(?:badge|button|subscribe)|spotify[-_]?(?:badge|button|listen)|youtube[-_]?(?:badge|button|listen|subscribe))").unwrap()
});
static RE_PODCAST_BADGE_HREF: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:podcasts\.apple\.com|open\.spotify\.com/show|feeds\.|/rss(?:\.xml|/)?(?:$|[?#]))").unwrap()
});
static RE_MD_PODCAST_BADGE_LINE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?im)^[ \t]*(?:\[!\[([^\]]*)\]\(([^)\n]+)\)\]\([^)\n]+\)|!\[([^\]]*)\]\(([^)\n]+)\))[ \t]*$\n?"#).unwrap()
});
static RE_MEDIUM_BYLINE_LINK_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["'][^"']*source=post_page---byline[^"']*["'][^>]*>[\s\S]{0,600}?</a>"#).unwrap()
});
static RE_MEDIUM_MIN_READ_BLOCK_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<(?:p|span|div)\b[^>]*>\s*\d{1,3}\s*min\s+read(?:[\s·•|/-]*[^<]{0,40})?\s*</(?:p|span|div)>"#).unwrap()
});
static RE_MEDIUM_DASH_SEP_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<(?:p|span)\b[^>]*>\s*(?:--|·|•)\s*</(?:p|span)>"#).unwrap()
});
static RE_MD_MEDIUM_MASTHEAD_LINE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*(?:!\[[^\]]*\]\([^)\n]*(?:miro\.medium\.com/v2/resize:fill:|cdn-images-1\.medium\.com/fit/c/)[^)\n]*\)|\[[^\]]+\]\([^)\n]*source=post_page---byline[^)\n]*\)|\d{1,3}\s*min\s+read[^\n]{0,40}|--|·)[ \t]*$\n?").unwrap()
});
static RE_JINA_SKIP_NAV_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)^\s*<p\b[^>]*>\s*<a\b[^>]*>Skip to (?:main )?content</a>\s*##\s*Site Navigation\s*</p>(?:\s*<p\b[^>]*>[\s\S]{0,400}?</p>){0,6}"#).unwrap()
});
static RE_JINA_SKIP_NAV_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)^\s*\[Skip to (?:main )?content\]\([^)]+\)\s*#{1,6}\s*Site Navigation[\s\S]{0,1200}?\n\n").unwrap()
});
static RE_SKIP_CONTENT_HREF_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*\[Skip to (?:main )?content\]\([^)\n]+\)[ \t]*(?:##[ \t]*Site Navigation)?[ \t]*$\n?").unwrap()
});
static RE_ETHYCA_CONSENT_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)^\s*We use cookies and similar technologies.*?Consent powered by Ethyca[^\n]*\n+").unwrap()
});
static RE_SITE_NAV_TO_H1_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)#{1,6}[ \t]+Site Navigation.*?(\r?\n#[ \t]+\S)").unwrap()
});
static RE_SQUARESPACE_MENU_TO_H1_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)Open Menu Close Menu.*?(\r?\n#[ \t]+\S)").unwrap()
});
static RE_SITE_NAV_TO_H1_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)<h[1-6]\b[^>]*>\s*Site Navigation\s*</h[1-6]>.*?(<h1\b[^>]*>)").unwrap()
});
static RE_SQUARESPACE_MENU_TO_H1_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)Open Menu Close Menu.*?(<h1\b[^>]*>)").unwrap()
});
static RE_MD_TRAILING_COMMENTS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?im)(?:^|\n)(?:[-*][ \t]+\[print\]\([^)\n]+\)\s*\n+)?#{1,6}[ \t]+comments[ \t]*\n[\s\S]*$"#).unwrap()
});
static RE_MR_MENU_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)<ul\b[^>]*>(?:\s*<li\b[^>]*>[\s\S]{0,300}?</li>){1,20}\s*</ul>").unwrap()
});
static RE_REG_READ_MORE_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)<h[1-6]\b[^>]*>\s*READ\s+MORE:?\s*</h[1-6]>\s*(?:<ul\b[^>]*>[\s\S]*?</ul>|<ol\b[^>]*>[\s\S]*?</ol>)").unwrap()
});
static RE_REG_READ_MORE_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)(?:^|\n)#{1,6}[ \t]+READ[ \t]+MORE:?[ \t]*\n+(?:[ \t]*[-*][ \t]+[^\n]*(?:\n|$))+").unwrap()
});
static RE_REG_AUTHOR_FIG_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<figure\b[^>]*>\s*<img\b[^>]*image\.theregister\.com/[^"']*(?:width=360|cropw=)[^>]*>\s*</figure>"#).unwrap()
});
static RE_REG_PUBLISHED_HTML: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)<span\b[^>]*>\s*<span\b[^>]*>\s*Published\s*</span>\s*<time\b[^>]*>[^<]+</time>\s*</span>").unwrap()
});
static RE_REG_PUBLISHED_MD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*Published[ \t]+[A-Za-z]+[ \t]+\d{1,2}[ \t]+[A-Za-z]+[ \t]+\d{4}[ \t]*//[ \t]*\d{1,2}:\d{2}[ \t]*UTC[ \t]*$\n?").unwrap()
});
static RE_MD_MR_MENU_LINE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*(?:[-*][ \t]+)?\[(?:About Marginal Revolution|Archive|Our Books|Our Textbook: Modern Principles of Economics|Marginal Revolution University|Interesting People & Sites|Blogs We Like|Contact Us|Our Web Pages|Podcasts?)\]\([^)\n]+\)[ \t]*$\n?").unwrap()
});
static RE_IMG_NO_SRC: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)<img\b(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap()
});
static RE_HAS_NONEMPTY_SRC: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)\bsrc\s*=\s*(?:"[^"]+"|'[^']+'|[^\s>"']+)"#).unwrap()
});
static RE_FA_MORE_BY_UL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<ul\b[^>]*>\s*<li\b[^>]*>\s*<a\b[^>]*href\s*=\s*["'][^"']*/authors/[^"']*["'][^>]*>\s*More\s+by\s+[^<]+</a>\s*</li>\s*</ul>"#).unwrap()
});
static RE_FA_ACTION_LINK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["'][^"']*(?:/subscribe|/user/login\?destination=)[^"']*["'][^>]*>\s*(?:Print|Save)\s*</a>"#).unwrap()
});
static RE_MD_FA_ACTION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?im)^[ \t]*(?:[-*][ \t]+)?\[(?:Print|Save|More by [^\]\n]+)\]\([^)\n]*(?:/subscribe|/user/login\?destination=|/authors/)[^)\n]*\)[ \t]*$\n?").unwrap()
});
static RE_SUBSTACK_AVATAR_IMG: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)<img\b[^>]*(?:alt\s*=\s*["'][^"']*'s avatar["']|substackcdn\.com/image/fetch/[^"']*w_(?:32|36|40),h_(?:32|36|40)[^"']*)[^>]*>"#).unwrap()
});
static RE_SUBSTACK_MASTHEAD_H1: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<h1\b[^>]*>\s*<a\b[^>]*href\s*=\s*["']/["'][^>]*>[\s\S]{1,160}?</a>\s*</h1>"#).unwrap()
});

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
    clean_article_html_with_title(raw_html, None)
}

/// Same as `clean_article_html`, plus structural leading-chrome pruning that removes
/// duplicate leading `<h1>`/`<h2>` headings matching `expected_title`, nav/breadcrumb lists,
/// cookie banners, and standalone action/meta links before the first substantive body block.
pub fn clean_article_html_with_title(raw_html: &str, expected_title: Option<&str>) -> String {
    clean_article_html_with_context(raw_html, expected_title, None)
}

/// Same as `clean_article_html_with_title`, plus relative `<img src="/...">` resolution
/// against `base_url` and universal tail-noise truncation.
pub fn clean_article_html_with_context(
    raw_html: &str,
    expected_title: Option<&str>,
    base_url: Option<&str>,
) -> String {
    if raw_html.trim().is_empty() {
        return String::new();
    }
    let precleaned = RE_REFERRER_LEAK.replace_all(raw_html, "");
    let precleaned_no_media = RE_MEDIA_CSS.replace_all(&precleaned, " ");
    let chrome_tags = [
        "nav", "header", "footer", "aside", "menu", "form", "button", "select", "option",
        "textarea", "input", "noscript", "svg", "template", "dialog",
    ];
    let mut builder = ammonia::Builder::default();
    builder
        .rm_tags(chrome_tags)
        .add_clean_content_tags(chrome_tags)
        .add_tags(["figure", "figcaption", "iframe"])
        .add_tag_attributes("a", ["target"])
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

    let sanitized = builder.clean(&precleaned_no_media).to_string();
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
    let with_target_blank = RE_EXTERNAL_ANCHOR.replace_all(&without_bad_iframes, |caps: &regex::Captures| {
        let mut attrs = caps[1].to_string();
        if !RE_HAS_TARGET.is_match(&attrs) {
            attrs.push_str(r#" target="_blank""#);
        }
        if !RE_HAS_REL.is_match(&attrs) {
            attrs.push_str(r#" rel="noopener noreferrer""#);
        }
        format!("<a{attrs}>")
    });
    let without_avatars = RE_SUBSTACK_AVATAR_IMG.replace_all(&with_target_blank, "");
    let without_masthead = RE_SUBSTACK_MASTHEAD_H1.replace_all(&without_avatars, "");
    let without_signin_li = RE_VENDOR_SIGNIN_LI.replace_all(&without_masthead, "");
    let without_signin_a = RE_VENDOR_SIGNIN_LINK.replace_all(&without_signin_li, "");
    let without_ready_cta = RE_VENDOR_READY_CTA.replace_all(&without_signin_a, "");
    let without_demo_a = RE_VENDOR_DEMO_LINK.replace_all(&without_ready_cta, "");
    let without_mr_menu = RE_MR_MENU_HTML.replace_all(&without_demo_a, |caps: &regex::Captures| {
        let block = &caps[0];
        let lower = block.to_ascii_lowercase();
        if lower.contains("about marginal revolution")
            || lower.contains("our textbook: modern principles")
            || (lower.contains("marginalrevolution.com/about")
                && lower.contains("marginalrevolution.com/books"))
        {
            String::new()
        } else {
            block.to_string()
        }
    });
    let without_reg_rm = RE_REG_READ_MORE_HTML.replace_all(&without_mr_menu, "");
    let without_reg_fig = RE_REG_AUTHOR_FIG_HTML.replace_all(&without_reg_rm, "");
    let without_reg_pub = RE_REG_PUBLISHED_HTML.replace_all(&without_reg_fig, "");
    let without_fa_more = RE_FA_MORE_BY_UL.replace_all(&without_reg_pub, "");
    let without_fa_actions = RE_FA_ACTION_LINK.replace_all(&without_fa_more, "");
    let without_srcless_imgs = RE_IMG_NO_SRC.replace_all(&without_fa_actions, |caps: &regex::Captures| {
        let tag = &caps[0];
        if RE_HAS_NONEMPTY_SRC.is_match(tag) {
            tag.to_string()
        } else {
            String::new()
        }
    });
    let deduped = deduplicate_html_caption_blocks(without_srcless_imgs.trim());
    let without_cp_filter = RE_LEADING_CP_FILTER_YEAR_HTML.replace_all(&deduped, |caps: &regex::Captures| {
        if caps[0].len() <= 20_000 {
            String::new()
        } else {
            caps[0].to_string()
        }
    });
    let without_sl_authors = RE_LEADING_SECURELIST_AUTHORS_HTML.replace_all(&without_cp_filter, "");
    let without_medium_head = RE_LEADING_MEDIUM_NAV_HTML.replace(&without_sl_authors, "");
    let without_reg_ad = RE_REG_AD_HTML.replace_all(&without_medium_head, "");
    let without_med_caption = RE_MEDIUM_IMG_CAPTION_HTML.replace_all(&without_reg_ad, "");
    let without_med_byline = RE_MEDIUM_BYLINE_LINK_HTML.replace_all(&without_med_caption, "");
    let without_med_readtime = RE_MEDIUM_MIN_READ_BLOCK_HTML.replace_all(&without_med_byline, "");
    let without_med_dash = RE_MEDIUM_DASH_SEP_HTML.replace_all(&without_med_readtime, "");
    let without_skip_nav = RE_JINA_SKIP_NAV_HTML.replace(&without_med_dash, "");
    let without_comment_p = RE_HTML_COMMENT_PERMALINK.replace_all(&without_skip_nav, "");
    let without_podcast_badges = strip_podcast_badges_html(&without_comment_p);
    let without_ars_comments = RE_ARS_COMMENTS_LINK_HTML.replace_all(&without_podcast_badges, "");
    let without_reg_dup_author = RE_REG_DUP_AUTHOR_DIV_HTML.replace_all(&without_ars_comments, "");
    let without_u42_clock = RE_UNIT42_CLOCK_HTML.replace_all(&without_reg_dup_author, "");
    let without_u42_rel = RE_UNIT42_RELATED_PRODUCTS_HTML.replace_all(&without_u42_clock, "");
    let without_atlantic_on = RE_ATLANTIC_ON_UL_HTML.replace_all(&without_u42_rel, "");
    let without_ethyca = RE_ETHYCA_P_HTML.replace_all(&without_atlantic_on, "");
    let without_site_nav_h1 = strip_prefix_to_cap1_if_bounded(&without_ethyca, &RE_SITE_NAV_TO_H1_HTML, 12000);
    let without_sqsp_menu_h1 = strip_prefix_to_cap1_if_bounded(&without_site_nav_h1, &RE_SQUARESPACE_MENU_TO_H1_HTML, 12000);
    let without_mr_thankyou = strip_leading_match_within(&without_sqsp_menu_h1, &RE_MR_SUB_THANKYOU_HTML, 800);
    let without_fa_issue = strip_leading_match_within(&without_mr_thankyou, &RE_FA_NEW_ISSUE_BANNER_HTML, 800);
    let without_lead_sp_p = strip_leading_match_within(&without_fa_issue, &RE_LEADING_SPONSORED_P_HTML, 800);
    let unproxied = rewrite_image_proxy_urls(&without_lead_sp_p, base_url);
    let without_trailing_comments = strip_trailing_comments_html(&unproxied);
    let without_tail_noise = strip_tail_noise_html(&without_trailing_comments);
    let without_leading_sponsored = strip_leading_sponsored_block_html(&without_tail_noise);
    strip_leading_chrome_html(&without_leading_sponsored, expected_title)
}

fn strip_podcast_badges_html(html: &str) -> String {
    let is_badge_attrs = |attrs: &str| -> bool {
        let lower = attrs.to_ascii_lowercase();
        let has_alt_or_title_match = (lower.contains("alt=") || lower.contains("title="))
            && RE_PODCAST_BADGE_ALT.is_match(attrs);
        let has_src_match = lower.contains("src=") && RE_PODCAST_BADGE_SRC.is_match(attrs);
        has_alt_or_title_match || has_src_match
    };

    let step1 = RE_PODCAST_BADGE_LINK_HTML.replace_all(html, |caps: &regex::Captures| {
        let a_attrs = &caps[1];
        let img_attrs = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let full = &caps[0];
        let href_is_podcast = RE_PODCAST_BADGE_HREF.is_match(a_attrs);
        if href_is_podcast || is_badge_attrs(img_attrs) || RE_PODCAST_BADGE_ALT.is_match(full) || RE_PODCAST_BADGE_SRC.is_match(full) {
            String::new()
        } else {
            full.to_string()
        }
    });

    let step2 = RE_PODCAST_BADGE_IMG_HTML.replace_all(&step1, |caps: &regex::Captures| {
        if is_badge_attrs(&caps[1]) {
            String::new()
        } else {
            caps[0].to_string()
        }
    });

    RE_EMPTY_WRAPPER_HTML.replace_all(&step2, "").into_owned()
}

fn is_small_leading_avatar_img(el: &scraper::node::Element) -> bool {
    if el.name() != "img" {
        return false;
    }
    let width = el
        .attr("width")
        .and_then(|w| w.trim().trim_end_matches("px").parse::<u32>().ok());
    let height = el
        .attr("height")
        .and_then(|h| h.trim().trim_end_matches("px").parse::<u32>().ok());
    if width.map(|w| w <= 96).unwrap_or(false) || height.map(|h| h <= 96).unwrap_or(false) {
        return true;
    }
    let src = el.attr("src").unwrap_or("").to_ascii_lowercase();
    src.contains("miro.medium.com/v2/resize:fill:")
        || src.contains("cdn-images-1.medium.com/fit/c/")
        || src.contains("logo")
        || src.contains("avatar")
        || src.contains("icon")
        || src.contains("gravatar")
}

/// Detects comments-only extractions (e.g. Marginal Revolution pages where Readability/Jina
/// captured the `Comments` thread instead of the post body).
pub fn is_comments_only_content(raw: &str) -> bool {
    if raw.trim().is_empty() {
        return false;
    }
    let plain = RE_HTML_TAG_ANY.replace_all(raw, " ");
    let collapsed = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let head: String = collapsed.chars().take(600).collect::<String>().to_ascii_lowercase();
    let head_trimmed = head.trim_start();

    if head_trimmed.starts_with("comments")
        || head_trimmed.starts_with("## comments")
        || head_trimmed.starts_with("# comments")
        || head_trimmed.starts_with("### comments")
        || (head_trimmed.starts_with("print") && head_trimmed.contains("comments"))
        || (head_trimmed.starts_with("* [print](") && head_trimmed.contains("comments"))
        || (head_trimmed.starts_with("- [print](") && head_trimmed.contains("comments"))
    {
        return true;
    }

    let raw_head: String = raw.chars().take(1200).collect::<String>().to_ascii_lowercase();
    if raw_head.contains("commentid=") || raw_head.contains("permalink to this comment") {
        let words_before_comments = head_trimmed
            .find("comments")
            .map(|idx| head_trimmed[..idx].split_whitespace().count())
            .unwrap_or(0);
        if words_before_comments < 30 {
            return true;
        }
    }

    false
}

fn strip_leading_match_within(html: &str, re: &Regex, max_start: usize) -> String {
    if let Some(m) = re.find(html) {
        if m.start() <= max_start {
            return format!("{}{}", &html[..m.start()], &html[m.end()..]);
        }
    }
    html.to_string()
}

fn percent_decode_basic(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn rewrite_image_proxy_urls(html: &str, base_url: Option<&str>) -> String {
    let step1 = RE_IMAGE_PROXY_SRC.replace_all(html, |caps: &regex::Captures| {
        let decoded = percent_decode_basic(&caps[1]);
        if decoded.starts_with("https://") || decoded.starts_with("http://") {
            format!(r#"src="{}""#, escape_html_attr(&decoded))
        } else {
            caps[0].to_string()
        }
    });
    let Some(base) = base_url.and_then(|u| Url::parse(u.trim()).ok()) else {
        return step1.into_owned();
    };
    RE_RELATIVE_IMG_SRC
        .replace_all(&step1, |caps: &regex::Captures| {
            let rel = &caps[1];
            if let Ok(joined) = base.join(rel) {
                if joined.scheme() == "https" || joined.scheme() == "http" {
                    return format!(r#"src="{}""#, escape_html_attr(joined.as_str()));
                }
            }
            caps[0].to_string()
        })
        .into_owned()
}

fn strip_tail_noise_html(html: &str) -> String {
    // 1. Multi-article bleed (e.g. Risk and Cyber trailing unrelated <article> cards)
    let mut working = if let Some(m) = RE_MULTI_ARTICLE_BLEED.find(html) {
        let prefix = &html[..m.start() + "</article>".len()];
        let prefix_plain = RE_HTML_TAG_ANY.replace_all(prefix, " ");
        if prefix_plain.split_whitespace().count() >= 30 {
            prefix.to_string()
        } else {
            html.to_string()
        }
    } else {
        html.to_string()
    };

    // 2. Earliest unambiguous end-of-article footer/CTA marker with >= 30 words before it
    let mut earliest: Option<usize> = None;
    for re in RE_TAIL_CUT_PATTERNS.iter() {
        if let Some(m) = re.find(&working) {
            let prefix = &working[..m.start()];
            let prefix_plain = RE_HTML_TAG_ANY.replace_all(prefix, " ");
            if prefix_plain.split_whitespace().count() >= 30 {
                earliest = Some(earliest.map_or(m.start(), |e| e.min(m.start())));
            }
        }
    }
    if let Some(cut_at) = earliest {
        working.truncate(cut_at);
        working = working.trim_end().to_string();
    }

    // 3. Trailing Register-style /tag/ link run (preserving closing </article> if present)
    let stripped_tags = RE_TRAILING_REG_TAGS_HTML.replace(&working, "$1");
    stripped_tags.trim_end().to_string()
}

fn strip_trailing_comments_html(html: &str) -> String {
    if let Some(m) = RE_TRAILING_COMMENTS_HTML.find(html) {
        let prefix = &html[..m.start()];
        let prefix_plain = RE_HTML_TAG_ANY.replace_all(prefix, " ");
        if prefix_plain.split_whitespace().count() >= 30 {
            return prefix.trim_end().to_string();
        }
    }
    html.to_string()
}

fn find_balanced_close_tag(s: &str, tag: &str) -> Option<usize> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let lower = s.to_ascii_lowercase();
    let mut depth = 0usize;
    let mut idx = 0usize;
    while idx < lower.len() {
        let next_open = lower[idx..].find(&open).map(|p| idx + p);
        let next_close = lower[idx..].find(&close).map(|p| idx + p);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                // Ensure the tag boundary matches `<div ` or `<div>`, not `<divider>`
                let after = lower.as_bytes().get(o + open.len()).copied();
                if matches!(after, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
                    depth += 1;
                }
                idx = o + open.len();
            }
            (_, Some(c)) => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
                idx = c + close.len();
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => return None,
        }
    }
    None
}

fn strip_leading_sponsored_block_html(html: &str) -> String {
    let Some(h_match) = RE_LEADING_SPONSORED_HEADING_HTML.find_iter(html).find(|m| {
        if m.start() > 600 {
            return false;
        }
        let lower = m.as_str().to_ascii_lowercase();
        lower.contains("(sponsored)")
            || lower.contains("(sponsor)")
            || lower.contains("[sponsored]")
            || lower.contains("[sponsor]")
            || lower.contains("brought to you by")
            || lower.contains("sponsored by")
            || lower.contains("presently sponsored by")
    }) else {
        return html.to_string();
    };
    let sponsor_href = RE_ANCHOR_HREF
        .captures(h_match.as_str())
        .map(|c| c[1].to_string());
    let mut cursor = h_match.end();
    let rest = &html[cursor..];
    let mut offset = 0usize;

    for _ in 0..6 {
        let slice = &rest[offset..];
        let trimmed_len = slice.len() - slice.trim_start().len();
        offset += trimmed_len;
        let s = &rest[offset..];

        if s.starts_with("<div") || s.starts_with("<figure") {
            let tag = if s.starts_with("<figure") { "figure" } else { "div" };
            if let Some(end_idx) = find_balanced_close_tag(s, tag) {
                let block = &s[..end_idx];
                if block.contains("<img") && block.len() < 3000 {
                    offset += block.len();
                    continue;
                }
            }
        }
        if s.starts_with("<p") {
            if let Some(end_rel) = s.find("</p>") {
                let block = &s[..end_rel + 4];
                let lower = block.to_ascii_lowercase();
                let same_href = sponsor_href
                    .as_deref()
                    .map(|h| !h.is_empty() && block.contains(h))
                    .unwrap_or(false);
                let is_promo = lower.contains("rate limits and terms apply")
                    || lower.contains("terms apply")
                    || lower.contains("get started today")
                    || lower.contains("learn more")
                    || (lower.starts_with("<p><a ") && block.len() < 350)
                    || (lower.contains("<img") && block.len() < 2000);
                if same_href || is_promo {
                    offset += block.len();
                    continue;
                }
            }
        }
        if s.starts_with("<hr") {
            if let Some(gt) = s.find('>') {
                offset += gt + 1;
            }
        }
        break;
    }

    cursor += offset;
    format!("{}{}", &html[..h_match.start()], &html[cursor..])
}

fn is_leading_category_tag(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 28 {
        return false;
    }
    if lower.ends_with('.') || lower.ends_with('?') || lower.ends_with('!') {
        return false;
    }
    matches!(
        lower.as_str(),
        "os platforms"
            | "storage"
            | "security"
            | "software"
            | "ai + ml"
            | "ai & ml"
            | "cloud"
            | "networks"
            | "hardware"
            | "on-prem"
            | "off-prem"
            | "systems"
            | "databases"
            | "cybercrime"
            | "patches"
            | "virtualization"
            | "servers"
            | "networking"
            | "personal tech"
            | "devops"
            | "open source"
            | "enterprise"
            | "data center"
            | "general"
            | "conference"
            | "inc"
            | "opinion"
    )
}

fn is_duplicated_author_byline(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 10 || trimmed.len() > 160 {
        return false;
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() < 10 {
        return false;
    }
    let chars: Vec<char> = compact.chars().collect();
    for len in 6..=32.min(chars.len() / 2) {
        if chars[..len]
            .iter()
            .zip(chars[len..len * 2].iter())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return true;
        }
    }
    false
}

fn normalize_title_key(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_leading_cookie_banner(text_lower: &str) -> bool {
    text_lower.starts_with("we use cookies and similar")
        || text_lower.starts_with("manage your tracker preferences")
        || text_lower.starts_with("this website uses cookies")
        || text_lower.starts_with("we value your privacy")
        || text_lower.starts_with("data sales, sharing, and targeted advertising")
        || text_lower.starts_with("we may transfer or share your personal information")
        || text_lower.starts_with("audio playback is not supported on your browser")
}

fn is_leading_action_or_meta_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "--"
            | "—"
            | "·"
            | "•"
            | "share"
            | "print"
            | "save"
            | "listen"
            | "copy link"
            | "sign in"
            | "log in"
            | "get a demo"
            | "book a demo"
            | "subscribe"
            | "read more"
            | "read more:"
            | "skip to content"
            | "skip to main content"
            | "commentary"
            | "posts"
            | "read our latest report"
            | "click here"
            | "access dfir labs"
            | "get in touch"
            | "sitemap"
            | "open in app"
            | "write"
            | "search"
            | "privacy policy"
    ) {
        return true;
    }
    if lower.contains("min read") && lower.len() <= 60 {
        return true;
    }
    if lower.starts_with("published ") && lower.contains("utc") && lower.len() <= 60 {
        return true;
    }
    false
}

fn is_leading_nav_list(node: ego_tree::NodeRef<'_, scraper::Node>) -> bool {
    let mut li_count = 0usize;
    let mut link_li_count = 0usize;
    let mut total_text_len = 0usize;
    let mut kw_hits = 0usize;

    for child in node.children() {
        if let scraper::Node::Element(el) = child.value() {
            if el.name() != "li" {
                continue;
            }
            li_count += 1;
            let txt = collect_plain_text(child);
            total_text_len += txt.len();
            let has_link = child.descendants().any(|d| {
                matches!(d.value(), scraper::Node::Element(e) if e.name() == "a")
            });
            if has_link {
                link_li_count += 1;
            }
            if matches!(
                txt.as_str(),
                "home"
                    | "about"
                    | "blog"
                    | "news"
                    | "posts"
                    | "archive"
                    | "search"
                    | "sign in"
                    | "log in"
                    | "subscribe"
                    | "contact"
                    | "facebook"
                    | "twitter"
                    | "rss feed"
                    | "insights"
                    | "general"
                    | "conference"
                    | "threat research center"
                    | "about marginal revolution"
                    | "our books"
                    | "our textbook: modern principles of economics"
            ) {
                kw_hits += 1;
            }
        }
    }

    if li_count < 3 {
        return false;
    }
    let avg_len = total_text_len / li_count;
    let link_ratio = (link_li_count * 100) / li_count;
    // Drop pure nav/breadcrumb/share lists (short links with high link ratio or nav keywords)
    (link_ratio >= 66 && avg_len <= 32) || kw_hits >= 2
}

fn escape_html_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn serialize_html_node(node: ego_tree::NodeRef<'_, scraper::Node>, out: &mut String) {
    match node.value() {
        scraper::Node::Text(t) => {
            for ch in t.text.chars() {
                match ch {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    _ => out.push(ch),
                }
            }
        }
        scraper::Node::Element(el) => {
            let tag = el.name();
            out.push('<');
            out.push_str(tag);
            for (name, val) in el.attrs() {
                out.push(' ');
                out.push_str(name);
                out.push_str("=\"");
                out.push_str(&escape_html_attr(val));
                out.push('"');
            }
            out.push('>');
            if !matches!(tag, "img" | "br" | "hr" | "meta" | "link" | "source" | "wbr") {
                for c in node.children() {
                    serialize_html_node(c, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
        _ => {}
    }
}

fn prune_leading_chrome_children(
    parent: ego_tree::NodeRef<'_, scraper::Node>,
    expected_title_norm: Option<&str>,
    stopped: &mut bool,
    out: &mut String,
) {
    for child in parent.children() {
        if *stopped {
            serialize_html_node(child, out);
            continue;
        }
        match child.value() {
            scraper::Node::Text(t) => {
                let txt = t.text.trim();
                if txt.is_empty() {
                    continue;
                }
                if is_leading_action_or_meta_text(txt) {
                    continue;
                }
                if txt.len() >= 80 {
                    *stopped = true;
                }
                serialize_html_node(child, out);
            }
            scraper::Node::Element(el) => {
                let tag = el.name();
                if matches!(tag, "div" | "section" | "article" | "main") {
                    if tag == "div" {
                        let div_text = collect_plain_text(child);
                        let has_media_or_prose = child.descendants().any(|d| {
                            matches!(d.value(), scraper::Node::Element(e) if matches!(e.name(), "img" | "p" | "ul" | "ol" | "figure" | "table" | "pre" | "blockquote" | "iframe"))
                        });
                        if !has_media_or_prose && is_duplicated_author_byline(&div_text) {
                            continue;
                        }
                    }
                    let mut inner_out = String::new();
                    prune_leading_chrome_children(child, expected_title_norm, stopped, &mut inner_out);
                    if !inner_out.trim().is_empty() {
                        out.push('<');
                        out.push_str(tag);
                        out.push('>');
                        out.push_str(&inner_out);
                        out.push_str("</");
                        out.push_str(tag);
                        out.push('>');
                    }
                    continue;
                }

                if matches!(tag, "ul" | "ol") && is_leading_nav_list(child) {
                    continue;
                }

                if matches!(tag, "h1" | "h2" | "h3") {
                    let h_text = collect_plain_text(child);
                    if let Some(exp) = expected_title_norm {
                        if !exp.is_empty()
                            && exp.len() >= 8
                            && normalize_title_key(&h_text) == exp
                        {
                            continue;
                        }
                    }
                    *stopped = true;
                    serialize_html_node(child, out);
                    continue;
                }

                if tag == "a" {
                    let txt = collect_plain_text(child);
                    let has_logo_img = child.descendants().any(|d| {
                        matches!(d.value(), scraper::Node::Element(e) if e.name() == "img" && e.attr("src").map(|s| s.to_ascii_lowercase().contains("logo")).unwrap_or(false))
                    });
                    let has_non_logo_img = child.descendants().any(|d| {
                        matches!(d.value(), scraper::Node::Element(e) if e.name() == "img")
                    }) && !has_logo_img;
                    let has_tag_href = el
                        .attr("href")
                        .map(|h| h.to_ascii_lowercase().contains("/tag/"))
                        .unwrap_or(false);
                    if has_logo_img
                        || (!has_non_logo_img
                            && (is_leading_action_or_meta_text(&txt)
                                || is_leading_category_tag(&txt)
                                || (has_tag_href && txt.len() <= 40)))
                    {
                        continue;
                    }
                    if has_non_logo_img {
                        *stopped = true;
                    }
                    serialize_html_node(child, out);
                    continue;
                }

                if matches!(tag, "p" | "span" | "h3" | "h4" | "h5" | "h6") {
                    let txt = collect_plain_text(child);
                    let has_img = child.descendants().any(|d| {
                        matches!(d.value(), scraper::Node::Element(e) if e.name() == "img")
                    });
                    if !has_img {
                        let txt_lower = txt.to_ascii_lowercase();
                        let has_link = child.descendants().any(|d| {
                            matches!(d.value(), scraper::Node::Element(e) if e.name() == "a")
                        });
                        if is_leading_action_or_meta_text(&txt)
                            || is_leading_cookie_banner(&txt)
                            || is_leading_category_tag(&txt)
                            || (tag == "p" && is_duplicated_author_byline(&txt))
                            || (tag == "p" && txt_lower.contains("rate limits and terms apply"))
                            || (tag == "p" && has_link && txt_lower.starts_with("try ") && txt.len() <= 45)
                        {
                            continue;
                        }
                        let starts_numbered = txt
                            .chars()
                            .take_while(|c| c.is_ascii_digit())
                            .count()
                            > 0
                            && txt.contains(". ");
                        if starts_numbered || txt.len() >= 80 {
                            *stopped = true;
                        }
                    } else {
                        *stopped = true;
                    }
                    serialize_html_node(child, out);
                    continue;
                }

                if tag == "img" {
                    if is_small_leading_avatar_img(el) {
                        continue;
                    }
                    *stopped = true;
                    serialize_html_node(child, out);
                    continue;
                }

                if matches!(tag, "table" | "pre" | "blockquote" | "iframe" | "figure") {
                    *stopped = true;
                    serialize_html_node(child, out);
                    continue;
                }

                serialize_html_node(child, out);
            }
            _ => {}
        }
    }
}

fn strip_prefix_to_cap1_if_bounded(input: &str, re: &Regex, max_bytes: usize) -> String {
    if let Some(caps) = re.captures(input) {
        if let (Some(m), Some(c1)) = (caps.get(0), caps.get(1)) {
            if m.start() <= 3000 && c1.start() <= max_bytes {
                return input[c1.start()..].trim_start().to_string();
            }
        }
    }
    input.to_string()
}

/// Structurally removes leading duplicate titles, nav/breadcrumb/share lists, cookie banners,
/// logo links, and standalone action/meta links until the first substantive article body block.
fn strip_leading_chrome_html(html: &str, expected_title: Option<&str>) -> String {
    if html.trim().is_empty() {
        return String::new();
    }
    let exp_norm = expected_title
        .map(normalize_title_key)
        .filter(|s| !s.is_empty());
    let working_owned;
    let working: &str = if let Some(exp) = exp_norm.as_deref() {
        if exp.len() >= 8 {
            let mut cut_end: Option<usize> = None;
            for caps in RE_LEADING_TITLE_H12_HTML.captures_iter(html) {
                let m = caps.get(0).unwrap();
                if m.start() > 12000 {
                    break;
                }
                let inner_plain = RE_HTML_TAG_ANY.replace_all(&caps[1], " ");
                let h_norm = normalize_title_key(&inner_plain);
                if h_norm == exp || (exp.len() >= 20 && h_norm.starts_with(exp)) {
                    let after_plain = RE_HTML_TAG_ANY.replace_all(&html[m.end()..], " ");
                    if after_plain.split_whitespace().count() >= 40 {
                        cut_end = Some(m.end());
                    }
                    break;
                }
            }
            if let Some(end_idx) = cut_end {
                working_owned = html[end_idx..].to_string();
                &working_owned
            } else {
                html
            }
        } else {
            html
        }
    } else {
        html
    };
    let frag = scraper::Html::parse_fragment(working);
    let mut stopped = false;
    let mut out = String::with_capacity(working.len());
    prune_leading_chrome_children(*frag.root_element(), exp_norm.as_deref(), &mut stopped, &mut out);
    let trimmed = out.trim();
    // Safety fallback: never wipe out an entire short article
    if trimmed.is_empty() && !html.trim().is_empty() {
        html.to_string()
    } else {
        trimmed.to_string()
    }
}

fn node_contains_media_or_link(node: ego_tree::NodeRef<'_, scraper::Node>) -> bool {
    for child in node.descendants() {
        if let scraper::Node::Element(el) = child.value() {
            if matches!(el.name(), "img" | "a" | "iframe" | "table" | "pre" | "code" | "video" | "audio") {
                return true;
            }
        }
    }
    false
}

fn collect_plain_text(node: ego_tree::NodeRef<'_, scraper::Node>) -> String {
    let mut buf = String::new();
    for desc in node.descendants() {
        if let scraper::Node::Text(t) = desc.value() {
            buf.push_str(&t.text);
            buf.push(' ');
        }
    }
    normalize_block_key(&buf)
}

fn serialize_deduped_html_node(
    node: ego_tree::NodeRef<'_, scraper::Node>,
    seen_captions: &mut HashSet<String>,
    out: &mut String,
) {
    for child in node.children() {
        match child.value() {
            scraper::Node::Text(t) => {
                for ch in t.text.chars() {
                    match ch {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        _ => out.push(ch),
                    }
                }
            }
            scraper::Node::Element(el) => {
                let tag = el.name();
                let mut caption_key_to_record: Option<String> = None;
                if matches!(tag, "div" | "figcaption") && !node_contains_media_or_link(child) {
                    let norm = collect_plain_text(child);
                    if norm.is_empty() {
                        continue;
                    }
                    if norm.len() >= 25 && norm.len() <= 450 {
                        if seen_captions.contains(&norm) {
                            continue;
                        }
                        caption_key_to_record = Some(norm);
                    }
                }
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
                    serialize_deduped_html_node(child, seen_captions, out);
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
                if let Some(key) = caption_key_to_record {
                    seen_captions.insert(key);
                }
            }
            _ => {}
        }
    }
}

/// Removes duplicate text-only `<div>` / `<figcaption>` caption containers (e.g., Ars Technica
/// responsive/lightbox gallery captions repeated 3-4 times per image) while preserving all images,
/// links, tables, and unique body prose.
fn deduplicate_html_caption_blocks(html: &str) -> String {
    if html.is_empty() || (!html.contains("<div") && !html.contains("<figcaption")) {
        return html.to_string();
    }
    let frag = scraper::Html::parse_fragment(html);
    let mut seen_captions: HashSet<String> = HashSet::new();
    let mut out = String::with_capacity(html.len());
    serialize_deduped_html_node(*frag.root_element(), &mut seen_captions, &mut out);
    out.trim().to_string()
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
    let without_md_signin = RE_MD_VENDOR_SIGNIN.replace_all(&without_ars_ctrl, "");
    let without_md_ready = RE_MD_VENDOR_READY_CTA.replace_all(&without_md_signin, "");
    let without_md_demo = RE_MD_VENDOR_DEMO.replace_all(&without_md_ready, "");
    let without_md_mr = RE_MD_MR_MENU_LINE.replace_all(&without_md_demo, "");
    let without_md_comment_links = RE_MD_COMMENT_PERMALINK.replace_all(&without_md_mr, "");
    let without_md_trailing_comments = if let Some(m) = RE_MD_TRAILING_COMMENTS.find(&without_md_comment_links) {
        let prefix = &without_md_comment_links[..m.start()];
        if prefix.split_whitespace().count() >= 30 {
            prefix.trim_end().to_string()
        } else {
            without_md_comment_links.into_owned()
        }
    } else {
        without_md_comment_links.into_owned()
    };
    let without_md_reg_rm = RE_REG_READ_MORE_MD.replace_all(&without_md_trailing_comments, "\n\n");
    let without_md_reg_pub = RE_REG_PUBLISHED_MD.replace_all(&without_md_reg_rm, "");
    let without_md_fa = RE_MD_FA_ACTION.replace_all(&without_md_reg_pub, "");
    let without_md_skip_nav = RE_JINA_SKIP_NAV_MD.replace(&without_md_fa, "");
    let without_md_ethyca = strip_leading_match_within(&without_md_skip_nav, &RE_ETHYCA_CONSENT_MD, 2500);
    let without_md_site_nav_h1 = strip_prefix_to_cap1_if_bounded(&without_md_ethyca, &RE_SITE_NAV_TO_H1_MD, 12000);
    let without_md_sqsp_h1 = strip_prefix_to_cap1_if_bounded(&without_md_site_nav_h1, &RE_SQUARESPACE_MENU_TO_H1_MD, 12000);
    let without_md_skip_line = RE_SKIP_CONTENT_HREF_MD.replace_all(&without_md_sqsp_h1, "");
    let without_md_podcast = RE_MD_PODCAST_BADGE_LINE.replace_all(&without_md_skip_line, |caps: &regex::Captures| {
        let alt = caps.get(1).or_else(|| caps.get(3)).map(|m| m.as_str()).unwrap_or("");
        let src = caps.get(2).or_else(|| caps.get(4)).map(|m| m.as_str()).unwrap_or("");
        let full = &caps[0];
        if RE_PODCAST_BADGE_ALT.is_match(alt)
            || RE_PODCAST_BADGE_SRC.is_match(src)
            || RE_PODCAST_BADGE_HREF.is_match(full)
        {
            String::new()
        } else {
            full.to_string()
        }
    });
    let without_md_medium = RE_MD_MEDIUM_MASTHEAD_LINE.replace_all(&without_md_podcast, "");
    let collapsed = RE_EXCESS_NEWLINES.replace_all(without_md_medium.trim(), "\n\n");
    let without_front_matter = strip_leading_front_matter_noise(&collapsed);
    deduplicate_consecutive_blocks(&without_front_matter)
}

/// Strips common leading site/newsletter chrome reported via Synapse Feedback:
/// - Wix / doc-site leading "top of page" / "Search" lines
/// - Repeated "DOWNLOAD THE FULL REPORT" CTA banners & report cover headers
/// - Substack publication masthead + avatar + leading "(Sponsored)" blocks
fn strip_leading_front_matter_noise(md: &str) -> String {
    let blocks: Vec<&str> = md
        .split("\n\n")
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .collect();

    // 1. Strip leading short navigation/CTA chrome blocks ("top of page", "Search", "top of pageSearch",
    //    "DOWNLOAD THE FULL REPORT" links regardless of tracking URL length, Substack mastheads & avatar images)
    let mut cleaned_head: Vec<&str> = Vec::with_capacity(blocks.len());
    for (idx, b) in blocks.into_iter().enumerate() {
        if idx < 8 {
            let lower = b.to_ascii_lowercase();
            let is_chrome = lower == "top of page"
                || lower == "search"
                || lower == "top of pagesearch"
                || lower.starts_with("top of page")
                || lower == "download the full report"
                || lower.starts_with("[download the full report](")
                || lower.starts_with("[![") && lower.contains("'s avatar")
                || (lower.contains("'s avatar") && lower.contains("substackcdn.com"))
                || (lower.starts_with("# cybersecurity monthly market review") && b.len() < 160)
                || (lower.starts_with("cybersecurity monthly market review") && b.len() < 160)
                || (lower.starts_with("# [") && lower.contains("newsletter](") && b.len() < 180)
                || (lower.starts_with("[![") && lower.contains("newsletter") && b.len() < 400);
            if is_chrome {
                continue;
            }
        }
        cleaned_head.push(b);
    }
    let mut blocks = cleaned_head;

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

    blocks.join("\n\n")
}

pub fn is_generic_title(title: &str) -> bool {
    let norm = title.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "" | "read more" | "read article" | "untitled" | "home" | "index" | "link" | "click here"
    )
}

fn is_latin_letter(c: char) -> bool {
    let cp = c as u32;
    c.is_ascii_alphabetic()
        || (0x00C0..=0x00D6).contains(&cp)
        || (0x00D8..=0x00F6).contains(&cp)
        || (0x00F8..=0x024F).contains(&cp)
        || (0x1E00..=0x1EFF).contains(&cp)
}

/// Detects titles predominantly written in a non-Latin script (Cyrillic, CJK, Arabic, etc.),
/// matching Synapse's TypeScript `isNonEnglishTitle` filter while preserving accented Latin
/// characters, emojis, and isolated non-Latin symbols.
pub fn is_non_english_title(title: &str) -> bool {
    let mut total_letters: usize = 0;
    let mut latin_letters: usize = 0;
    for ch in title.chars() {
        if ch.is_alphabetic() {
            total_letters += 1;
            if is_latin_letter(ch) {
                latin_letters += 1;
            }
        }
    }
    if total_letters == 0 {
        return false;
    }
    let non_latin = total_letters - latin_letters;
    non_latin >= 4 && (non_latin as f64 / total_letters as f64) >= 0.30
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

    #[test]
    fn deduplicates_ars_technica_gallery_captions_in_html() {
        let dune_html = r#"
        <div>
          <div>
            <a href="https://cdn.arstechnica.net/wp-content/uploads/2026/12/dune13.jpg">
              <img alt="scene" src="https://cdn.arstechnica.net/wp-content/uploads/2026/12/dune13-1024x707.jpg">
            </a>
            <div>
              Chani and Paul nonetheless had twins together before their final estrangement.
              <div>Warner Bros.</div>
            </div>
          </div>
          <div>
            <div>
              <div>
                <span>Chani and Paul nonetheless had twins together before their final estrangement.</span>
                <span>Warner Bros.</span>
              </div>
            </div>
          </div>
        </div>
        <div>
          <div>
            <div>
              <span>Chani and Paul nonetheless had twins together before their final estrangement.</span>
              <span>Warner Bros.</span>
            </div>
          </div>
        </div>
        "#;
        let clean = clean_article_html(dune_html);
        assert_eq!(
            clean.matches("Chani and Paul nonetheless had twins together").count(),
            1
        );
        assert!(clean.contains("dune13-1024x707.jpg"));
    }

    #[test]
    fn enforces_target_blank_on_external_links_and_strips_substack_avatars() {
        let html = r##"
          <h1><a href="/"><span>ByteByteGo Newsletter</span></a></h1>
          <img alt="ByteByteGo's avatar" src="https://substackcdn.com/image/fetch/w_36,h_36/avatar.png" width="36" height="36">
          <p>1. <a href="https://x.com/lilybatch/status/2132887146675724728">How to AI-proof the tax system</a>.</p>
          <p><a href="#section-2">Jump</a></p>
        "##;
        let clean = clean_article_html(html);
        assert!(!clean.contains("ByteByteGo's avatar"));
        assert!(!clean.contains("ByteByteGo Newsletter"));
        assert!(clean.contains(r#"target="_blank""#));
        assert!(clean.contains(r##"href="#section-2""##));
    }

    #[test]
    fn detects_non_english_titles_while_preserving_accented_latin() {
        assert!(is_non_english_title(
            "Talk: Clojure, интерфейсы и потерянные смыслы @ Организованное программирование"
        ));
        assert!(!is_non_english_title("Review: With Dune Part III, we have a sci-fi trilogy"));
        assert!(!is_non_english_title("🍿 Netflix: Café résumé naïve"));
    }

    #[test]
    fn strips_vendor_sign_in_and_get_a_demo_chrome() {
        let wiz_html = r#"<div><div><ul><li><a href="https://app.wiz.io/login" target="_blank">Sign in</a></li></ul><a href="/demo?cta_source=blog&amp;cta_placement=nav">Get a demo</a></div><article><p>Wiz Research collaborated with Google DeepMind on Gemini Titanium.</p></article><div><h2>Ready to see Wiz in action?</h2><a href="/demo">Get a demo</a><a href="/demo"><span>Get a demo</span><span></span></a></div></div>"#;
        let clean_html = clean_article_html(wiz_html);
        assert!(clean_html.contains("Wiz Research collaborated with Google DeepMind"));
        assert!(!clean_html.to_ascii_lowercase().contains("sign in"));
        assert!(!clean_html.to_ascii_lowercase().contains("get a demo"));
        assert!(!clean_html.to_ascii_lowercase().contains("ready to see wiz in action"));

        let wiz_md = "- [Sign in](https://app.wiz.io/login)\n [Get a demo](/demo?cta_source=blog&cta_placement=nav)\n\nWiz Research collaborated with Google DeepMind on Gemini Titanium.\n\n## Ready to see Wiz in action?\n\n[Get a demo](/demo)  [Get a demo](/demo)";
        let clean_md = clean_article_markdown(wiz_md);
        assert!(clean_md.contains("Wiz Research collaborated with Google DeepMind"));
        assert!(!clean_md.to_ascii_lowercase().contains("sign in"));
        assert!(!clean_md.to_ascii_lowercase().contains("get a demo"));
        assert!(!clean_md.to_ascii_lowercase().contains("ready to see wiz in action"));
    }

    #[test]
    fn strips_marginal_revolution_menus_and_register_read_more_blocks() {
        let mr_html = r#"<ul><li><a href="https://marginalrevolution.com/about">About Marginal Revolution</a></li><li><a href="https://marginalrevolution.com/ai-archive/">Archive</a></li><li><a href="https://marginalrevolution.com/books">Our Books</a></li><li><a href="https://marginalrevolution.com/our-textbook">Our Textbook: Modern Principles of Economics</a></li></ul><p>Actual essay about Santa.</p>"#;
        let clean_mr_html = clean_article_html(mr_html);
        assert!(clean_mr_html.contains("Actual essay about Santa."));
        assert!(!clean_mr_html.contains("About Marginal Revolution"));
        assert!(!clean_mr_html.contains("Our Textbook"));

        let mr_md = "- [About Marginal Revolution](https://marginalrevolution.com/about)\n- [Archive](https://marginalrevolution.com/ai-archive/)\n- [Our Books](https://marginalrevolution.com/books)\n\nActual essay about Santa.";
        let clean_mr_md = clean_article_markdown(mr_md);
        assert!(clean_mr_md.contains("Actual essay about Santa."));
        assert!(!clean_mr_md.contains("About Marginal Revolution"));

        let reg_md = "Published thu 24 Dec 2026 // 12:39 UTC\n\n### READ MORE\n\n- [#### Enterprises eye PostgreSQL](/databases/2026/12/18/foo)\n- [#### Oracle squashes critical bug](/security/2026/12/17/bar)\n\nOracle will end support for older Solaris versions.";
        let clean_reg_md = clean_article_markdown(reg_md);
        assert!(clean_reg_md.contains("Oracle will end support for older Solaris versions."));
        assert!(!clean_reg_md.contains("READ MORE"));
        assert!(!clean_reg_md.contains("Published thu 24 Dec 2026"));
    }

    #[test]
    fn strips_srcless_broken_imgs_and_foreign_affairs_actions() {
        let fa_html = r#"<figure><img alt="A cemetery near Moscow" height="420" width="630"><figcaption>A cemetery</figcaption></figure><ul><li><a href="/authors/tatiana-stanovaya">More by Tatiana Stanovaya</a></li></ul><div><a href="/subscribe">Print</a><a href="/user/login?destination=/ukraine/foo">Save</a></div><p>Plenty of Russian elites privately want the war to end.</p><img alt="Valid" src="https://example.com/valid.jpg">"#;
        let clean_fa_html = clean_article_html(fa_html);
        assert!(clean_fa_html.contains("Plenty of Russian elites privately want the war to end."));
        assert!(clean_fa_html.contains("https://example.com/valid.jpg"));
        assert!(!clean_fa_html.contains("A cemetery near Moscow"));
        assert!(!clean_fa_html.contains("More by Tatiana Stanovaya"));
        assert!(!clean_fa_html.contains(">Print<"));
        assert!(!clean_fa_html.contains(">Save<"));

        let fa_md = "- [More by Tatiana Stanovaya](/authors/tatiana-stanovaya)\n\n[Print](/subscribe)\n\n[Save](/user/login?destination=/ukraine/foo)\n\nPlenty of Russian elites privately want the war to end.";
        let clean_fa_md = clean_article_markdown(fa_md);
        assert!(clean_fa_md.contains("Plenty of Russian elites privately want the war to end."));
        assert!(!clean_fa_md.contains("More by Tatiana Stanovaya"));
        assert!(!clean_fa_md.contains("[Print]("));
        assert!(!clean_fa_md.contains("[Save]("));
    }

    #[test]
    fn structural_leading_chrome_pruner_cleans_menus_dup_titles_and_preserves_link_posts() {
        let dirty = r#"
          <div>
            <ul>
              <li><a href="https://example.com/share">Facebook</a></li>
              <li><a href="https://example.com/tweet">Twitter</a></li>
              <li><a href="https://example.com/rss">RSS Feed</a></li>
            </ul>
            <h1>Real Article Title Here</h1>
            <p>We use cookies and similar technologies to serve you targeted ads.</p>
            <p><a href="/subscribe">Subscribe</a></p>
            <p>This is the genuine opening paragraph of the article with enough prose text to count as real content.</p>
          </div>
        "#;
        let cleaned = clean_article_html_with_title(dirty, Some("Real Article Title Here"));
        assert!(!cleaned.contains("Facebook"));
        assert!(!cleaned.contains("RSS Feed"));
        assert!(!cleaned.contains("<h1>Real Article Title Here</h1>"));
        assert!(!cleaned.contains("We use cookies"));
        assert!(!cleaned.contains(">Subscribe<"));
        assert!(cleaned.contains("genuine opening paragraph"));

        // Safety invariant: Marginal Revolution numbered link posts must be preserved untouched
        let mr_links = r#"<p>1. <a href="https://example.com/a">Link A</a></p><p>2. <a href="https://example.com/b">Link B</a></p><p>3. <a href="https://example.com/c">Link C</a></p>"#;
        let cleaned_links = clean_article_html_with_title(mr_links, Some("Thursday assorted links"));
        assert!(cleaned_links.contains("Link A"));
        assert!(cleaned_links.contains("Link B"));
        assert!(cleaned_links.contains("Link C"));
    }

    #[test]
    fn cleans_bytebytego_sponsored_cloudflare_proxy_and_register_byline() {
        let bbg_html = r#"<article><div><h2><a href="https://go.bytebytego.com/antigravity_122226">Build with Gemini in Google Antigravity. (Sponsored)</a></h2><div><figure><a href="https://go.bytebytego.com/antigravity_122226"><div><img src="https://substackcdn.com/ad.png" alt=""></div></a></figure></div><p>Google Antigravity is made for how you ship. <em>Rate Limits and Terms apply.</em></p><p><a href="https://go.bytebytego.com/antigravity_122226">Try Google Antigravity</a></p><p>Model merging is a process by which you can create a new model by combining weights.</p></div></article>"#;
        let bbg_clean = clean_article_html_with_title(bbg_html, Some("How To Make A Stronger Model"));
        assert!(!bbg_clean.contains("Google Antigravity"));
        assert!(bbg_clean.contains("Model merging is a process"));

        // Orphaned ByteByteGo promo paragraphs (when heading was already removed in an earlier pass)
        let bbg_orphan = r#"<article><div><p><span>Google Antigravity is made for how you actually ship software now. </span><em>Rate Limits and Terms apply.</em></p><p><a href="https://go.bytebytego.com/antigravity_122226">Try Google Antigravity</a></p><p>Model merging is a process by which you can create a new model by combining weights.</p></div></article>"#;
        let bbg_orphan_clean = clean_article_html_with_title(bbg_orphan, Some("How To Make A Stronger Model"));
        assert!(!bbg_orphan_clean.contains("Google Antigravity"));
        assert!(bbg_orphan_clean.contains("Model merging is a process"));

        let cf_html = r#"<img src="/_image?href=https%3A%2F%2Fblog.cloudflare.com%2F_emdash%2Fapi%2Fmedia%2Ffile%2Fabc.png&amp;w=1999"><p>Real article body.</p>"#;
        let cf_clean = clean_article_html(cf_html);
        assert!(cf_clean.contains(r#"src="https://blog.cloudflare.com/_emdash/api/media/file/abc.png""#));
        assert!(!cf_clean.contains("/_image?href="));

        let reg_html = r#"<article><div><a href="/tag/os%20platforms"><p>os platforms</p></a><p>Bliss, bloom ... or just boom</p><div><div><span>Richard Speed</span><a href="/author/richard-speed"><span>Richard</span><span>Speed</span></a><span>MICROSOFT ECOSYSTEM REPORTER</span></div></div></div><div><p>Microsoft closed out 2026 with a year-end message to Windows Insiders.</p></div></article>"#;
        let reg_clean = clean_article_html_with_title(reg_html, Some("Microsoft summons the ghost of Windows XP"));
        assert!(!reg_clean.contains("os platforms"));
        assert!(!reg_clean.contains("MICROSOFT ECOSYSTEM REPORTER"));
        assert!(reg_clean.contains("Microsoft closed out 2026"));

        let reg_partner = r#"<article><div><p>storage</p><p>PARTNER CONTENT: A new center of gravity</p><div><div><span>Mrinal Kochar</span><span>Mrinal</span><span>Kochar</span><span>Senior Vice President, Engineering, Sandisk</span></div></div></div><div><p>For more than a decade, AI infrastructure design has walked a familiar path.</p></div></article>"#;
        let reg_partner_clean = clean_article_html_with_title(reg_partner, Some("Memory-centric design"));
        assert!(!reg_partner_clean.contains(">storage<"));
        assert!(!reg_partner_clean.contains("MrinalKochar"));
        assert!(reg_partner_clean.contains("For more than a decade"));
    }

    #[test]
    fn resolves_relative_imgs_and_strips_universal_llm_audit_chrome_v228() {
        let rel_html = r#"<img src="/media/blog/chart.png" alt="Chart"><p>Real article body text here.</p>"#;
        let rel_clean = clean_article_html_with_context(
            rel_html,
            Some("Analytics Agent"),
            Some("https://github.blog/ai-and-ml/qubot/"),
        );
        assert!(rel_clean.contains(r#"src="https://github.blog/media/blog/chart.png""#));

        let filler = "This is substantive prose text repeated enough times to easily exceed thirty words so tail truncation always triggers safely without ever emptying a short post. ".repeat(3);

        let substack = format!("<p>{filler}</p><h4>Discussion about this post</h4><div><h3>Ready for more?</h3><p>Get the app</p></div>");
        let ss_clean = clean_article_html(&substack);
        assert!(!ss_clean.contains("Discussion about this post"));
        assert!(!ss_clean.contains("Ready for more?"));
        assert!(ss_clean.contains("substantive prose text"));

        let medium = format!(r#"<div><a href="/sitemap/sitemap.xml">Sitemap</a><a href="https://play.google.com/store">Open in app</a><a href="/m/signin">Write</a></div><p>{filler}</p><p>Rules</p></a><a href="https://policy.medium.com/terms">Terms</a>"#);
        let med_clean = clean_article_html(&medium);
        assert!(!med_clean.contains("Sitemap"));
        assert!(!med_clean.contains("policy.medium.com"));
        assert!(med_clean.contains("substantive prose text"));

        let cp = format!(r#"<h2>FILTER BY YEAR</h2><ul><li><a href="/2026">2026</a></li></ul><p>{filler}</p><h2>SUBSCRIBE TO CYBER INTELLIGENCE REPORTS</h2><p>[contact-form-7 id="1"]</p>"#);
        let cp_clean = clean_article_html(&cp);
        assert!(!cp_clean.contains("FILTER BY YEAR"));
        assert!(!cp_clean.contains("SUBSCRIBE TO CYBER INTELLIGENCE REPORTS"));
        assert!(cp_clean.contains("substantive prose text"));

        let multi = format!("<article><p>{filler}</p></article><article><p>Unrelated teaser post</p></article>");
        let multi_clean = clean_article_html(&multi);
        assert!(multi_clean.contains("substantive prose text"));
        assert!(!multi_clean.contains("Unrelated teaser post"));

        let dup_h3 = r#"<h3>New Community Resource: Attribution to IP</h3><p>Actual resource description paragraph with enough content.</p>"#;
        let dup_h3_clean = clean_article_html_with_title(dup_h3, Some("New Community Resource: Attribution to IP"));
        assert!(!dup_h3_clean.contains("<h3>"));
        assert!(dup_h3_clean.contains("Actual resource description"));

        let onlycfo = r#"<h3><strong>Brought to you by… <a href="https://numeral.com">Numeral</a></strong></h3><p>Numeral automates sales tax. <a href="https://numeral.com">Learn more</a></p><p>Now here is the real GTM budget analysis.</p>"#;
        let oc_clean = clean_article_html(&onlycfo);
        assert!(!oc_clean.contains("Brought to you by"));
        assert!(oc_clean.contains("real GTM budget analysis"));
    }

    #[test]
    fn strips_v229_reg_ad_tag_links_medium_masthead_captions_and_cp_filter() {
        let filler = "This is substantive prose text repeated enough times to easily exceed forty words so duplicate title stripping and tail rules trigger safely without ever dropping real article content. ".repeat(4);

        // 1. Inline REG AD + leading /tag/ link + duplicated <p> author byline
        let reg_html = format!(
            r#"<a href="https://www.theregister.com/tag/saas">saas</a><p>Carly Page <a href="https://www.theregister.com/author/carly-page">Carly Page</a></p><p>Italy's competition watchdog has opened investigations.</p><p>REG AD</p><p>{filler}</p>"#
        );
        let reg_clean = clean_article_html_with_title(&reg_html, Some("Italy probes Google and Microsoft"));
        assert!(!reg_clean.contains(">saas<"));
        assert!(!reg_clean.contains("Carly Page"));
        assert!(!reg_clean.contains("REG AD"));
        assert!(reg_clean.contains("Italy's competition watchdog"));

        // 2. Medium masthead before duplicate <h1>, glued min read/date, "--", and image caption
        let med_html = format!(
            r#"<div><a href="https://detect.fyi">Detect FYI</a><p>Threat Detection Engineering</p><a href="https://medium.com/tag/ai">Artificial Intelligence</a><h1>When AI Joins the Intrusion Chain</h1><p>42 min readNov 22, 2026</p><p>--</p><p>{filler}</p><figcaption>Press enter or click to view image in full size</figcaption></div>"#
        );
        let med_clean = clean_article_html_with_title(&med_html, Some("When AI Joins the Intrusion Chain"));
        assert!(!med_clean.contains("Threat Detection Engineering"));
        assert!(!med_clean.contains("Artificial Intelligence"));
        assert!(!med_clean.contains("42 min readNov 22, 2026"));
        assert!(!med_clean.contains("<p>--</p>"));
        assert!(!med_clean.contains("Press enter or click to view image in full size"));
        assert!(med_clean.contains("substantive prose text"));

        // 3. Check Point FILTER BY YEAR with intervening </div>
        let cp_html = format!(
            r#"<div><h2>FILTER BY YEAR</h2></div><ul><li><a href="/2026">2026</a></li><li><a href="/2025">2025</a></li></ul><p>{filler}</p>"#
        );
        let cp_clean = clean_article_html(&cp_html);
        assert!(!cp_clean.contains("FILTER BY YEAR"));
        assert!(!cp_clean.contains(">2025<"));
        assert!(cp_clean.contains("substantive prose text"));
    }

    #[test]
    fn strips_v2210_overnight_audit_universal_chrome() {
        let filler = "This is substantive prose text repeated enough times to easily exceed forty words so every tail and duplicate-title truncation rule triggers safely without ever emptying a short article body. ".repeat(4);

        // 1. Marginal Revolution thank-you banner + Facebook/print tail
        let mr = format!(
            r#"<p>Thank-you! You've been successfully added to the Marginal Revolution email subscription list. # Santa</p><p>{filler}</p><ul><li><a href="https://www.facebook.com/sharer/sharer.php?u=x">Facebook</a></li></ul><ul><li><a href="https://marginalrevolution.com/post.html#print">print</a></li></ul>"#
        );
        let mr_clean = clean_article_html(&mr);
        assert!(!mr_clean.contains("successfully added"));
        assert!(!mr_clean.contains("Facebook"));
        assert!(!mr_clean.contains("#print"));
        assert!(mr_clean.contains("substantive prose text"));

        // 2. Ars Technica trailing N Comments link
        let ars = format!(
            r#"<p>{filler}</p><div><a href="https://arstechnica.com/science/foo/#comments" title="7 comments"> 7 Comments </a></div>"#
        );
        let ars_clean = clean_article_html(&ars);
        assert!(!ars_clean.contains("7 Comments"));
        assert!(ars_clean.contains("substantive prose text"));

        // 3. Foreign Affairs New Issue Out banner
        let fa = format!(
            r#"<div><p>New Issue Out</p><p><a href="/issues/2027">January/February 2027</a></p><a href="/issues/2027?ecw=hwg_maggiebanner">Read Now</a></div><article><p>{filler}</p></article>"#
        );
        let fa_clean = clean_article_html(&fa);
        assert!(!fa_clean.contains("New Issue Out"));
        assert!(!fa_clean.contains("Read Now"));
        assert!(fa_clean.contains("substantive prose text"));

        // 4. Medium privacy-policy tail + truncated title prefix match past 2,200 chars
        let pad = "<div>".repeat(250);
        let med = format!(
            r#"{pad}<div>Detect FYI</div><h1>When AI Joins the Intrusion Chain - Full Title Here</h1><p>{filler}</p><div><a href="https://policy.medium.com/medium-privacy-policy-f03bf92035c9"><p>Privacy</p></a></div>"#
        );
        let med_clean = clean_article_html_with_title(&med, Some("When AI Joins the Intrusion Chain"));
        assert!(!med_clean.contains("Detect FYI"));
        assert!(!med_clean.contains("medium-privacy-policy"));
        assert!(med_clean.contains("substantive prose text"));

        // 5. Check Point FILTER BY YEAR > 2000 chars
        let cp_pad = " \t\n".repeat(900);
        let cp = format!(
            r#"<div><h2>FILTER BY YEAR</h2></div><ul>{cp_pad}<li><a href="https://research.checkpoint.com/2026/">2026</a></li></ul><p>{filler}</p>"#
        );
        let cp_clean = clean_article_html(&cp);
        assert!(!cp_clean.contains("FILTER BY YEAR"));
        assert!(cp_clean.contains("substantive prose text"));

        // 6. The Register duplicated author div after long dek, OPINION tag, trailing tag box
        let reg = format!(
            r#"<article><p>OPINION</p><p>Feds take legacy alert system offline as researchers report possible theft of staff phone numbers and messages</p><div><span>Carly Page</span><a href="https://www.theregister.com/author/carly-page"><span>Carly</span><span>Page</span></a></div><p>{filler}</p><div><span><a href="/tag/security">security</a><a href="/tag/cyber-crime">cyber-crime</a></span></div></article>"#
        );
        let reg_clean = clean_article_html(&reg);
        assert!(!reg_clean.contains(">OPINION<"));
        assert!(!reg_clean.contains("Carly Page"));
        assert!(!reg_clean.contains("/tag/security"));
        assert!(reg_clean.contains("Feds take legacy alert system"));
        assert!(reg_clean.contains("substantive prose text"));

        // 7. Troy Hunt leading <p> sponsor block
        let th = format!(
            r#"<p><a href="https://report-uri.com/?src=troyhunt.com"><strong>Presently sponsored by:</strong> Report URI</a></p><p>{filler}</p>"#
        );
        let th_clean = clean_article_html(&th);
        assert!(!th_clean.contains("Presently sponsored by"));
        assert!(th_clean.contains("substantive prose text"));

        // 8. Unit 42 clock + Related Products + Contact us / Under Attack?
        let u42 = format!(
            r#"<div><span><img alt="Clock Icon" src="https://unit42.paloaltonetworks.com/icon-clock.svg"><span>4</span> min read</span><span>Related Products</span><div><a href="https://unit42.paloaltonetworks.com/product-category/unit-42-threat-intel-services/">Services</a></div><p>{filler}</p><a href="https://example.com/sales">Contact us</a><a href="https://www.paloaltonetworks.com/unit42/contact-unit42">Under Attack?</a></div>"#
        );
        let u42_clean = clean_article_html(&u42);
        assert!(!u42_clean.contains("icon-clock.svg"));
        assert!(!u42_clean.contains("Related Products"));
        assert!(!u42_clean.contains("Under Attack?"));
        assert!(u42_clean.contains("substantive prose text"));

        // 9. The Atlantic On / Privacy Policy / Ethyca / reCAPTCHA
        let atl = format!(
            r#"<ul><li>[x] On</li></ul><p><a href="https://www.theatlantic.com/privacy-policy/">Privacy Policy</a></p><p><a href="https://www.ethyca.com/janus">Consent powered by Ethyca</a></p><p>{filler}</p><p>This site is protected by reCAPTCHA and the Google Privacy Policy apply</p>"#
        );
        let atl_clean = clean_article_html(&atl);
        assert!(!atl_clean.contains("[x] On"));
        assert!(!atl_clean.contains("Ethyca"));
        assert!(!atl_clean.contains("reCAPTCHA"));
        assert!(atl_clean.contains("substantive prose text"));

        // 10. Substack footer (Terms + Start your Substack)
        let ss = format!(
            r#"<p>{filler}</p><div><a href="https://substack.com/tos">Terms</a><a href="https://substack.com/signup?utm_content=footer">Start your Substack</a></div>"#
        );
        let ss_clean = clean_article_html(&ss);
        assert!(!ss_clean.contains("Start your Substack"));
        assert!(!ss_clean.contains("substack.com/tos"));
        assert!(ss_clean.contains("substantive prose text"));
    }

    #[test]
    fn strips_podcast_badges_medium_bylines_comments_only_and_atlantic_skip_nav() {
        // 1. Podcast/platform subscribe badges (HTML & Markdown) — preserve editorial images
        let podcast_html = r#"
          <p>Weekly update notes from Oslo.</p>
          <p><a href="https://podcasts.apple.com/podcast/id123"><img src="https://example.com/apple-podcasts-badge.png" alt="Listen on Apple Podcasts"></a></p>
          <p><a href="https://www.youtube.com/@troyhunt"><img src="https://example.com/yt.png" alt="Watch and Listen on YouTube"></a></p>
          <p><a href="https://open.spotify.com/show/abc123"><img src="https://example.com/sp.png" alt="Listen on Spotify"></a></p>
          <p><a href="https://feeds.example.com/rss"><img src="https://example.com/rss.png" alt="Download via RSS"></a></p>
          <p><img src="https://example.com/spotify-architecture.png" alt="Spotify engineering diagram"></p>
        "#;
        let pc_clean = clean_article_html(podcast_html);
        assert!(!pc_clean.contains("Listen on Apple Podcasts"));
        assert!(!pc_clean.contains("Watch and Listen on YouTube"));
        assert!(!pc_clean.contains("Listen on Spotify"));
        assert!(!pc_clean.contains("Download via RSS"));
        assert!(pc_clean.contains("Spotify engineering diagram"));
        assert!(pc_clean.contains("Weekly update notes from Oslo."));

        let podcast_md = "Weekly update notes from Oslo.\n\n[![Listen on Apple Podcasts](https://example.com/ap.png)](https://podcasts.apple.com/podcast/id123)\n\n![Spotify engineering diagram](https://example.com/spotify-architecture.png)";
        let pc_md_clean = clean_article_markdown(podcast_md);
        assert!(!pc_md_clean.contains("Listen on Apple Podcasts"));
        assert!(pc_md_clean.contains("Spotify engineering diagram"));

        // 2. Medium publication byline masthead (even after subtitle h2) — keep article By: line
        let netflix_html = r#"<div><h2>Subtitle dek for the post</h2><div><a href="https://netflixtechblog.medium.com/?source=post_page---byline--68e747e53371"><img alt="Netflix TechBlog" height="32" src="https://miro.medium.com/v2/resize:fill:64:64/icon.png"></a><a href="https://netflixtechblog.medium.com/?source=post_page---byline--68e747e53371">Netflix Technology Blog</a></div><p>13 min read2 hours ago</p><p>--</p><p>By: Gerard Taylor, George Pesmazoglou</p><p>Everything in Netflix Ads today hangs off a chain of relationships.</p></div>"#;
        let nf_clean = clean_article_html(netflix_html);
        assert!(!nf_clean.contains("source=post_page---byline"));
        assert!(!nf_clean.contains("13 min read2 hours ago"));
        assert!(!nf_clean.contains("<p>--</p>"));
        assert!(nf_clean.contains("By: Gerard Taylor"));
        assert!(nf_clean.contains("Everything in Netflix Ads"));

        // 3. Comments-only detection & titled comment permalinks
        let mr_comments_html = r#"<ul><li><a href="https://marginalrevolution.com/post.html#print">print</a></li></ul><h2>Comments</h2><h3>Scott Sumner</h3><p>[#](https://marginalrevolution.com/post.html?commentID=161097823 "Permalink to this comment")</p>"#;
        assert!(is_comments_only_content(mr_comments_html));
        assert!(is_comments_only_content("print\n\n## Comments\n\nScott Sumner\n\n[#](https://marginalrevolution.com/post.html?commentID=161097823 \"Permalink to this comment\")"));
        assert!(!is_comments_only_content("<p>This is a full article with lots of prose about economics and markets before any discussion of comments appears at the end.</p>"));

        let perm_md = "Great post.\n\n[#](https://marginalrevolution.com/post.html?commentID=161097823 \"Permalink to this comment\")\n\nNext paragraph.";
        let perm_clean = clean_article_markdown(perm_md);
        assert!(!perm_clean.contains("commentID=161097823"));
        assert!(perm_clean.contains("Great post."));

        // 4. The Atlantic Jina Skip to content ## Site Navigation
        let atl_md = "[Skip to content](https://www.theatlantic.com/international/2026/12/foo/#main-content) ## Site Navigation\n\nActual Atlantic article body paragraph with substantive prose.";
        let atl_md_clean = clean_article_markdown(atl_md);
        assert!(!atl_md_clean.contains("Skip to content"));
        assert!(!atl_md_clean.contains("Site Navigation"));
        assert!(atl_md_clean.contains("Actual Atlantic article body"));

        // 5. v2.2.13: The Atlantic Ethyca cookie notice + mega-menu before H1
        let atl_full_md = "We use cookies and similar technologies to serve you interest-based ads.\n\nData Sales, Sharing, and Targeted Advertising\n\n- [x] On\n\n[Consent powered by Ethyca](https://www.ethyca.com/janus)\n\n## Site Navigation\n\n* [Ideas](https://www.theatlantic.com/ideas/)\n* [Global](https://www.theatlantic.com/international/)\n\n# The Pro-Netanyahu Mobs Are Sending a Message to Trump\n\nActual article body paragraph.";
        let atl_full_clean = clean_article_markdown(atl_full_md);
        assert!(!atl_full_clean.contains("Ethyca"));
        assert!(!atl_full_clean.contains("Site Navigation"));
        assert!(atl_full_clean.contains("# The Pro-Netanyahu Mobs Are Sending a Message to Trump"));
        assert!(atl_full_clean.contains("Actual article body paragraph."));

        let atl_full_html = "<h2>Site Navigation</h2><ul><li><a href=\"https://www.theatlantic.com/ideas/\">Ideas</a></li></ul><h1>The Pro-Netanyahu Mobs Are Sending a Message to Trump</h1><p>Actual article body paragraph with enough words to remain cleanly intact after structural chrome pruning runs on this document.</p>";
        let atl_full_html_clean = clean_article_html(atl_full_html);
        assert!(!atl_full_html_clean.contains("Site Navigation"));
        assert!(atl_full_html_clean.contains("Actual article body paragraph"));

        // 5b. v2.2.13: Atlantic mega-menu preceded by a short link/header line before H1
        let atl_prefixed_md = "[Global](https://www.theatlantic.com/international/)\n\n## Site Navigation\n\n* [Ideas](https://www.theatlantic.com/ideas/)\n\n# The Pro-Netanyahu Mobs Are Sending a Message to Trump\n\nActual article body paragraph.";
        let atl_prefixed_clean = clean_article_markdown(atl_prefixed_md);
        assert!(!atl_prefixed_clean.contains("Site Navigation"));
        assert!(atl_prefixed_clean.starts_with("# The Pro-Netanyahu Mobs Are Sending a Message to Trump"));

        // 6. v2.2.13: Squarespace Open Menu Close Menu announcement/nav header before H1
        let sqsp_md = "LOOKING FOR A PHOTOGRAPHY PRESENT IDEA THIS CHRISTMAS?\n\nOpen Menu Close Menu\n\n[Cart (0)](https://edinburghphotographyworkshop.com/cart)\n\n# Make 2027 Your Best Photography Year: 7 Resolutions That Work\n\nLooking for photography New Year's resolutions for 2027?";
        let sqsp_md_clean = clean_article_markdown(sqsp_md);
        assert!(!sqsp_md_clean.contains("Open Menu Close Menu"));
        assert!(!sqsp_md_clean.contains("Cart (0)"));
        assert!(sqsp_md_clean.contains("Make 2027 Your Best Photography Year"));
        assert!(sqsp_md_clean.contains("New Year's resolutions for 2027"));
    }
}
