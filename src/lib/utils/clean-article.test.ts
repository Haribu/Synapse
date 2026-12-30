import { describe, expect, it } from "bun:test";
import { cleanArticleHtml, cleanArticleMarkdown, isGenericTitle } from "./clean-article";
import { extractSnippet } from "../services/feed-fetcher";

describe("cleanArticleHtml - Hyperlink & Monolithic Text Preservation", () => {
  it("preserves hyperlinks without clipping or leaving dangling attributes (Bug 17/10/2026)", () => {
    const input = `<p>More than half a century ago, the Great Debate, as the French strategist Raymond Aron termed it, broke out between European countries and the <a href="https://www.foreignaffairs.com/regions/united-states">United States</a> over how to preserve European nuclear deterrence in the face of the Soviet Union’s expanding nuclear capabilities.</p>`;

    const cleaned = cleanArticleHtml(input);

    expect(cleaned).toContain(
      '<a href="https://www.foreignaffairs.com/regions/united-states" target="_blank" rel="noopener noreferrer">United States</a>'
    );
    expect(cleaned).toContain("More than half a century ago");
    expect(cleaned).not.toContain('href=""');
  });

  it("preserves multiple hyperlinks with URLs ending in .html or domains (Bug 16/10/2026)", () => {
    const input = `<p>As of Thursday morning, Starshield service was reportedly restored. But the outage revealed a vulnerability that hasn’t gone away, threatening <a href="https://foreignaffairs.com/infrastructure.html">water infrastructure as well.</a> And <a href="https://defenseone.com/global/2026/10/14/ukraine-races-to-field-faster-interceptors-as-russia-hammers-its-energy-grid/">small, cheap, fast drones controlled remotely by operators on the ground using Starshield</a> were grounded.</p>`;

    const cleaned = cleanArticleHtml(input);

    expect(cleaned).toContain(
      '<a href="https://foreignaffairs.com/infrastructure.html" target="_blank" rel="noopener noreferrer">water infrastructure as well.</a>'
    );
    expect(cleaned).toContain(
      '<a href="https://defenseone.com/global/2026/10/14/ukraine-races-to-field-faster-interceptors-as-russia-hammers-its-energy-grid/" target="_blank" rel="noopener noreferrer">small, cheap, fast drones controlled remotely by operators on the ground using Starshield</a>'
    );
  });

  it("safely splits truly monolithic plain-text paragraphs without dropping any text", () => {
    const sentence1 =
      "This is a monolithic paragraph without any HTML tags that exceeds six hundred characters in length.";
    const sentence2 =
      "It contains mentions of websites like example.com and version v1.0 software releases.";
    const sentence3 =
      "All sentences must be cleanly preserved without any missing characters or clipped fragments.";
    const sentence4 =
      "Even when repeated multiple times to exceed the length threshold for automatic splitting.";
    const longText = `${sentence1} ${sentence2} ${sentence3} ${sentence4} `.repeat(3).trim();

    const input = `<p>${longText}</p>`;
    const cleaned = cleanArticleHtml(input);

    expect(cleaned).toContain("example.com");
    expect(cleaned).toContain("v1.0");
    expect(cleaned).toContain(sentence1);
    expect(cleaned).toContain(sentence2);
    expect(cleaned).toContain(sentence3);
    expect(cleaned).toContain(sentence4);
  });
});

describe("cleanArticleMarkdown - Hyperlink Preservation", () => {
  it("preserves markdown links when stripping (opens in new window) warnings", () => {
    const input = `Here is a [link to proceedings (opens in new window)](https://example.com/proceedings) for review.`;
    const cleaned = cleanArticleMarkdown(input);

    expect(cleaned).toContain("[link to proceedings](https://example.com/proceedings)");
    expect(cleaned).not.toContain("(opens in new window)");
  });
});

describe("cleanArticleHtml - Cross-Site Scripting (XSS) & Active Content Sanitization", () => {
  it("strips inline DOM event handlers (onerror, onload, onclick)", () => {
    const input = `<p>Test <img src="x" onerror="alert(document.cookie)" onload="hack()"> with <a href="https://example.com" onclick="steal()">Link</a></p>`;
    const cleaned = cleanArticleHtml(input);

    expect(cleaned).not.toContain("onerror");
    expect(cleaned).not.toContain("onload");
    expect(cleaned).not.toContain("onclick");
    expect(cleaned).not.toContain("alert(document.cookie)");
    expect(cleaned).toContain('<a href="https://example.com" target="_blank" rel="noopener noreferrer">Link</a>');
  });

  it("neutralizes dangerous pseudo-protocols (javascript:, data:text/html)", () => {
    const input = `<p><a href="javascript:alert(1)">Click Me</a> and <iframe src="javascript:alert(2)"></iframe></p>`;
    const cleaned = cleanArticleHtml(input);

    expect(cleaned).not.toContain("javascript:alert(1)");
    expect(cleaned).not.toContain("<iframe");
    expect(cleaned).toContain('href="#"');
  });

  it("strips dangerous active tags (object, embed, applet, base)", () => {
    const input = `<object data="malicious.swf"></object><embed src="bad.pdf"><base href="https://attacker.com"><p>Content</p>`;
    const cleaned = cleanArticleHtml(input);

    expect(cleaned).not.toContain("<object");
    expect(cleaned).not.toContain("<embed");
    expect(cleaned).not.toContain("<base");
    expect(cleaned).toContain("<p>Content</p>");
  });

  it("preserves legitimate YouTube embed iframes with strict referrerpolicy inside the opening tag (Feedback 712cfe23)", () => {
    const input = `<div class="ars-video-container"><div class="relative"<iframe class="absolute" src="https://www.youtube.com/embed/uJqaGLmZpGo?start=0&wmode=transparent" allowfullscreen=""></iframe></div></div>`;
    const cleaned = cleanArticleHtml(input);

    expect(cleaned).toContain('<div class="relative"><iframe');
    expect(cleaned).toContain(
      'src="https://www.youtube.com/embed/uJqaGLmZpGo?start=0&amp;wmode=transparent"'
    );
    expect(cleaned).toContain('referrerpolicy="strict-origin-when-cross-origin"></iframe>');
    expect(cleaned).not.toContain("> referrerpolicy=");
    expect(cleaned).not.toContain('"> referrerpolicy=');
  });

  it("repairs previously leaked > referrerpolicy attribute outside iframe tags", () => {
    const corrupted = `<div class="relative"><iframe src="https://www.youtube.com/embed/uJqaGLmZpGo"> referrerpolicy="strict-origin-when-cross-origin"</iframe></div>`;
    const cleaned = cleanArticleHtml(corrupted);

    expect(cleaned).toContain(
      '<iframe src="https://www.youtube.com/embed/uJqaGLmZpGo" referrerpolicy="strict-origin-when-cross-origin"></iframe>'
    );
    expect(cleaned).not.toContain("> referrerpolicy=");
  });
});

describe("cleanArticleMarkdown & cleanArticleHtml - Malwarebytes / Kadence CSS & Empty-Alt Images (Feedback 769dcf80)", () => {
  it("strips leaked WordPress Kadence CSS rules and preserves empty-alt Markdown images ![](url)", () => {
    const rawHtml = `<p>.kt-inside-inner-col{padding-top:20px;padding-bottom:20px;}.kadence-column123 > .kt-inside-inner-col{margin-top:10px;}@media all and (max-width: 1024px){.kadence-column123 > .kt-inside-inner-col{padding-top:10px;}}Social media feeds are overflowing with eerie, AI-generated Halloween clips.</p><p><img src="https://www.malwarebytes.com/wp-content/uploads/sites/2/2026/10/halloween_1-1.png?w=1024" alt="" /></p><h3><strong>Something feel off? Check it before you click.</strong></h3><p>Use <strong>Malwarebytes Scam Guard</strong> to check links. <a href="https://www.malwarebytes.com/scam-guard">Try it free →</a></p>`;
    const rawMd = `.kt-inside-inner-col{padding-top:20px;padding-bottom:20px;}@media all and (max-width: 1024px){.kadence-column123 > .kt-inside-inner-col{padding-top:10px;}}Social media feeds are overflowing with eerie, AI-generated Halloween clips.

![](https://www.malwarebytes.com/wp-content/uploads/sites/2/2026/10/halloween_1-1.png?w=1024)

!

* * *

### **Something feel off? Check it before you click.**

Use **Malwarebytes Scam Guard** to check links. [Try it free →](https://www.malwarebytes.com/scam-guard)`;

    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "AI Halloween videos: Who’s getting your photos?"
    );
    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "AI Halloween videos: Who’s getting your photos?"
    );
    const snippet = extractSnippet(rawHtml, rawHtml);

    expect(cleanedHtml).not.toContain(".kt-inside-inner-col");
    expect(cleanedHtml).not.toContain("@media");
    expect(cleanedHtml).not.toContain("Malwarebytes Scam Guard");
    expect(cleanedHtml).toContain("Social media feeds are overflowing");
    expect(cleanedHtml).toContain("halloween_1-1.png");

    expect(cleanedMd).not.toContain(".kt-inside-inner-col");
    expect(cleanedMd).not.toContain("@media");
    expect(cleanedMd).not.toContain("Malwarebytes Scam Guard");
    expect(cleanedMd).toContain(
      "![](https://www.malwarebytes.com/wp-content/uploads/sites/2/2026/10/halloween_1-1.png?w=1024)"
    );
    expect(cleanedMd).not.toMatch(/(?:^|\n)!\s*(?:\n|$)/);

    expect(snippet).not.toContain(".kt-inside-inner-col");
    expect(snippet).toContain("Social media feeds are overflowing");
  });
});

describe("cleanArticleMarkdown & cleanArticleHtml - Lowy Institute / The Interpreter (Bug 25/10/2026)", () => {
  it("strips publication logos and wordmarks from Lowy Institute / The Interpreter markdown", () => {
    const input = `# Pacific women are already doing the work. COP31 must back them

![The Interpreter](https://www.lowyinstitute.org/themes/custom/lowy_theme/images/the-interpreter-logo.svg)

Image 4: The Interpreter

Jane Doe
25 October 2026 4 min read
Listen Copy link

Pacific women are on the front lines of climate adaptation across the region.`;

    const cleaned = cleanArticleMarkdown(
      input,
      "Pacific women are already doing the work. COP31 must back them"
    );

    expect(cleaned).not.toContain("![The Interpreter]");
    expect(cleaned).not.toContain("Image 4: The Interpreter");
    expect(cleaned).not.toContain("Listen Copy link");
    expect(cleaned).not.toContain("4 min read");
    expect(cleaned).toContain("Pacific women are on the front lines");
  });

  it("deduplicates repeated lead paragraphs and adjacent duplicate content in markdown", () => {
    const input = `Pacific women are on the front lines of climate adaptation across the region.

Pacific women are on the front lines of climate adaptation across the region.

They manage water security and build community resilience.`;

    const cleaned = cleanArticleMarkdown(input);

    const matches = cleaned.match(/Pacific women are on the front lines/g);
    expect(matches).not.toBeNull();
    expect(matches!.length).toBe(1);
    expect(cleaned).toContain("They manage water security and build community resilience.");
  });

  it("strips publication logos, audio toolbars, and duplicate paragraphs in HTML", () => {
    const input = `<div>
      <img src="https://www.lowyinstitute.org/sites/default/files/the-interpreter-logo.png" alt="The Interpreter" />
      <p>Image: The Interpreter</p>
      <p><a href="https://www.lowyinstitute.org/people/jane-doe">Jane Doe</a></p>
      <p>25 October 2026 4 min read</p>
      <p>Listen Copy link</p>
      <p>Pacific women are on the front lines of climate adaptation across the region.</p>
      <p>Pacific women are on the front lines of climate adaptation across the region.</p>
      <p>Second paragraph with unique research findings.</p>
    </div>`;

    const cleaned = cleanArticleHtml(input);

    expect(cleaned).not.toContain("the-interpreter-logo");
    expect(cleaned).not.toContain("Image: The Interpreter");
    expect(cleaned).not.toContain("Listen Copy link");
    expect(cleaned).not.toContain("4 min read");
    const matches = cleaned.match(/Pacific women are on the front lines/g);
    expect(matches).not.toBeNull();
    expect(matches!.length).toBe(1);
    expect(cleaned).toContain("Second paragraph with unique research findings.");
  });

  it("strips Sanity.io SVG wordmark links, pipe-delimited duplicate titles, newline-joined lead titles, and tail sections (Feedback ff5206e1)", () => {
    const title = "Australian rifles, private guns and PNG’s 2027 election";
    const mdInput = `# ${title}

[![Image 3: The Interpreter](https://cdn.sanity.io/images/5dcouzig/production/d6620f354868dc5293cf6b12f9ecd6561d361b25-269x44.svg)](https://www.lowyinstitute.org/the-interpreter/archive)|${title}

${title}
Gun violence has become a critical issue in Papua New Guinea ahead of the 2027 national election.

[Michael Kabuni](https://www.lowyinstitute.org/people/michael-kabuni)

28 October 2026 5 min read

The proliferation of high-powered firearms poses severe challenges for electoral security.

About the author
[![Image 5: Michael Kabuni](https://cdn.sanity.io/images/5dcouzig/production/avatar.jpg)](https://www.lowyinstitute.org/people/michael-kabuni)
## The Interpreter on Papua New Guinea
## Subscribe to
### Lowy Institute
![Image 10](https://www.lowyinstitute.org/images/31-bligh.svg)
Privacy notice: We use limited cookies to understand how visitors interact with our website.
Ok, got it`;

    const htmlInput = `<div>
      <p><a href="https://www.lowyinstitute.org/the-interpreter/archive"><img src="https://cdn.sanity.io/images/5dcouzig/production/d6620f354868dc5293cf6b12f9ecd6561d361b25-269x44.svg" alt="Image 3: The Interpreter"></a>|${title}</p>
      <p>${title}\nGun violence has become a critical issue in Papua New Guinea ahead of the 2027 national election.</p>
      <p><a href="https://www.lowyinstitute.org/people/michael-kabuni">Michael Kabuni</a></p>
      <p>28 October 2026 5 min read</p>
      <p>The proliferation of high-powered firearms poses severe challenges for electoral security.</p>
      <p>About the author</p>
      <p><a href="https://www.lowyinstitute.org/people/michael-kabuni">Michael Kabuni</a></p>
      <h2>The Interpreter on Papua New Guinea</h2>
      <h3>Lowy Institute</h3>
      <img src="https://www.lowyinstitute.org/images/31-bligh.svg" alt="31 Bligh">
      <p>Privacy notice: We use limited cookies to understand how visitors interact with our website.</p>
      <p>Ok, got it</p>
    </div>`;

    const cleanedMd = cleanArticleMarkdown(mdInput, title);
    const cleanedHtml = cleanArticleHtml(htmlInput, title);

    expect(cleanedMd).not.toContain("269x44.svg");
    expect(cleanedMd).not.toContain("31-bligh.svg");
    expect(cleanedMd).not.toContain("Image 3: The Interpreter");
    expect(cleanedMd).not.toContain(title);
    expect(cleanedMd).not.toContain("The Interpreter on Papua New Guinea");
    expect(cleanedMd).not.toContain("Privacy notice:");
    expect(cleanedMd).toContain("Gun violence has become a critical issue in Papua New Guinea");

    expect(cleanedHtml).not.toContain("269x44.svg");
    expect(cleanedHtml).not.toContain("31-bligh.svg");
    expect(cleanedHtml).not.toContain("Image 3: The Interpreter");
    expect(cleanedHtml).not.toContain(title);
    expect(cleanedHtml).not.toContain("The Interpreter on Papua New Guinea");
    expect(cleanedHtml).not.toContain("Privacy notice:");
    expect(cleanedHtml).toContain("Gun violence has become a critical issue in Papua New Guinea");
  });

  it("remaps Cloudflare-blocked Marginal Revolution image mirrors and enforces referrerpolicy='no-referrer' on img tags", () => {
    const rawHtml = `<p>Adam Nash has a <a href="https://adamnash.blog/2026/10/25/why-do-older-people-have-most-of-the-money/">good post</a> on wealth inequality:</p>
<p><a href="https://marginalrevolution.com/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.webp"><img fetchpriority="high" decoding="async" class="wp-image-94089 alignleft" src="https://marginalrevolution.com/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.webp" alt="Census wealth chart" width="404" height="261" /></a>…Every year, we pull the most recent data.</p>`;

    const rawMd = `Adam Nash has a [good post](https://adamnash.blog/2026/10/25/why-do-older-people-have-most-of-the-money/) on wealth inequality:

[![](https://marginalrevolution.com/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.webp)](https://marginalrevolution.com/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.webp)…Every year, we pull the most recent data.`;

    const cleanedHtml = cleanArticleHtml(rawHtml, "Inequality in Equal Land");
    const cleanedMd = cleanArticleMarkdown(rawMd, "Inequality in Equal Land");

    expect(cleanedHtml).toContain('referrerpolicy="no-referrer"');
    expect(cleanedHtml).not.toContain(
      "marginalrevolution.com/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.webp"
    );
    expect(cleanedHtml).toContain(
      "adamnash.blog/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.jpg"
    );

    expect(cleanedMd).not.toContain(
      "marginalrevolution.com/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.webp"
    );
    expect(cleanedMd).toContain(
      "adamnash.blog/wp-content/uploads/2026/10/us-household-median-net-worth-by-age-2024-3.jpg"
    );
  });

  it("unwraps ars-video-container and neutralizes absolute positioning on YouTube iframes (Bug 30/10/2026)", () => {
    const rawHtml = `<div class="ars-video-container"><div class="relative"><iframe class="absolute inset-0" src="https://www.youtube.com/embed/dQw4w9WgXcQ" allowfullscreen=""></iframe></div></div>
<p>Staff members share their favourite memories of Patrick Stewart.</p>`;

    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "Oh captain, our captain: Ars staff remembers Patrick Stewart"
    );

    expect(cleanedHtml).not.toContain("ars-video-container");
    expect(cleanedHtml).not.toContain('class="absolute inset-0"');
    expect(cleanedHtml).toContain('src="https://www.youtube.com/embed/dQw4w9WgXcQ"');
    expect(cleanedHtml).toContain(
      "Staff members share their favourite memories of Patrick Stewart."
    );
  });

  it("strips leading newsletter sponsored blocks and sponsor banner images (Bug 31/10/2026)", () => {
    const rawMd = `[![Brex Logo](https://cdn.substack.com/image/fetch/brex-banner.png)](https://www.brex.com)

Today's newsletter is brought to you by [Brex](https://www.brex.com) - The AI platform for finance teams.

# A $300M Earnout Goes Poof 🫠 | Pepsi vs Poppi

When Pepsi acquired Poppi, everyone celebrated the $300M earnout. But accounting disclosures show the truth.`;

    const rawHtml = `<div>
<p><a href="https://www.brex.com"><img src="https://cdn.substack.com/image/fetch/brex-banner.png" alt="Brex Logo"></a></p>
<p>Today's newsletter is brought to you by <a href="https://www.brex.com">Brex</a> - The AI platform for finance teams.</p>
<h1>A $300M Earnout Goes Poof 🫠 | Pepsi vs Poppi</h1>
<p>When Pepsi acquired Poppi, everyone celebrated the $300M earnout. But accounting disclosures show the truth.</p>
</div>`;

    const cleanedMd = cleanArticleMarkdown(rawMd, "A $300M Earnout Goes Poof 🫠 | Pepsi vs Poppi");
    const cleanedHtml = cleanArticleHtml(rawHtml, "A $300M Earnout Goes Poof 🫠 | Pepsi vs Poppi");

    expect(cleanedMd).not.toContain("brex-banner.png");
    expect(cleanedMd).not.toContain("brought to you by");
    expect(cleanedMd).toContain(
      "When Pepsi acquired Poppi, everyone celebrated the $300M earnout."
    );

    expect(cleanedHtml).not.toContain("brex-banner.png");
    expect(cleanedHtml).not.toContain("brought to you by");
    expect(cleanedHtml).toContain(
      "When Pepsi acquired Poppi, everyone celebrated the $300M earnout."
    );
  });

  it("strips Foreign Affairs leading front matter (author byline, comments count, share/print action bars) (Bug 31/10/2026)", () => {
    const rawMd = `By [Michael McFaul](https://www.foreignaffairs.com/authors/michael-mcfaul)

[14 Comments](https://www.foreignaffairs.com/comments)

Share | Save | Print | Download

Volume 104, Number 2

Despite battlefield setbacks, the Kremlin believes its endurance will outlast Western resolve.`;

    const rawHtml = `<div>
<p><a href="https://www.foreignaffairs.com/authors/michael-mcfaul">Michael McFaul</a></p>
<p><a href="#comments">14 Comments</a></p>
<p><a href="#">Share</a> | <a href="#">Save</a> | <a href="#">Print</a></p>
<p>Volume 104, Number 2</p>
<p>Despite battlefield setbacks, the Kremlin believes its endurance will outlast Western resolve.</p>
</div>`;

    const cleanedMd = cleanArticleMarkdown(rawMd, "Putin’s Strategy Is Working");
    const cleanedHtml = cleanArticleHtml(rawHtml, "Putin’s Strategy Is Working");

    expect(cleanedMd).not.toContain("Michael McFaul");
    expect(cleanedMd).not.toContain("14 Comments");
    expect(cleanedMd).not.toContain("Share | Save | Print");
    expect(cleanedMd).not.toContain("Volume 104");
    expect(cleanedMd).toContain(
      "Despite battlefield setbacks, the Kremlin believes its endurance will outlast Western resolve."
    );

    expect(cleanedHtml).not.toContain("Michael McFaul");
    expect(cleanedHtml).not.toContain("14 Comments");
    expect(cleanedHtml).not.toContain("Share");
    expect(cleanedHtml).not.toContain("Volume 104");
    expect(cleanedHtml).toContain(
      "Despite battlefield setbacks, the Kremlin believes its endurance will outlast Western resolve."
    );
  });

  it("strips The Register front matter (byline, forum comments, timestamp, Google promo, READ MORE list) and tail tags (Bug 03/11/2026)", () => {
    const rawMd = `'Weight-Space Programming' fiddles with nerd knobs to boost benchmark scores

Thomas Claburn[Thomas Claburn](https://www.theregister.com/author/thomas-claburn)AI AND SOFTWARE REPORTER

[0](https://forums.theregister.com/forum/all/2026/11/03/20263/)

Published Tue 03 Nov 2026 // 08:15 UTC

[Make us preferred on Google](https://google.com/preferences/source?q=theregister.com)

### READ MORE

*   #### [AI could break legal systems by finding previously hidden loopholes 14 hours ago](https://www.theregister.com/ai-and-ml/2026/11/02/ai-could-break-legal-systems-by-finding-previously-hidden-loopholes/5307066)
*   #### [Thieves pilfer environment variables from Trigger AI workflow tool 18 hours ago](https://www.theregister.com/security/2026/11/02/thieves-pilfer-environment-variables-from-trigger-ai-workflow-tool/5306998)

The outputs of AI models are the result of a complex interplay between neurons, weights, training, and inference.

[mit](https://www.theregister.com/tag/mit)[ai](https://www.theregister.com/tag/ai)[0](https://forums.theregister.com/forum/all/2026/11/03/20263/)
`;

    const rawHtml = `<p>&#39;Weight-Space Programming&#39; fiddles with nerd knobs to boost benchmark scores</p>
<p>Thomas Claburn<a href="https://www.theregister.com/author/thomas-claburn">Thomas Claburn</a>AI AND SOFTWARE REPORTER</p>
<p><a href="https://forums.theregister.com/forum/all/2026/11/03/20263/">0</a></p>
<p>Published Tue 03 Nov 2026 // 08:15 UTC</p>
<p><a href="https://google.com/preferences/source?q=theregister.com">Make us preferred on Google</a></p>
<h3>READ MORE</h3>
<ul>
<li><h4><a href="https://www.theregister.com/ai-and-ml/2026/11/02/ai-could-break-legal-systems-by-finding-previously-hidden-loopholes/5307066">AI could break legal systems</a></h4></li>
</ul>
<p>The outputs of AI models are the result of a complex interplay between neurons, weights, training, and inference.</p>
<p><a href="https://www.theregister.com/tag/mit">mit</a><a href="https://www.theregister.com/tag/ai">ai</a><a href="https://forums.theregister.com/forum/all/2026/11/03/20263/">0</a></p>`;

    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "Forget retraining - AI can now tweak another AI's weights"
    );
    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "Forget retraining - AI can now tweak another AI's weights"
    );

    expect(cleanedMd).not.toContain("Thomas Claburn");
    expect(cleanedMd).not.toContain("AI AND SOFTWARE REPORTER");
    expect(cleanedMd).not.toContain("forums.theregister.com");
    expect(cleanedMd).not.toContain("Published Tue 03 Nov 2026");
    expect(cleanedMd).not.toContain("Make us preferred on Google");
    expect(cleanedMd).not.toContain("READ MORE");
    expect(cleanedMd).not.toContain("theregister.com/tag/");
    expect(cleanedMd).toContain(
      "The outputs of AI models are the result of a complex interplay between neurons, weights, training, and inference."
    );

    expect(cleanedHtml).not.toContain("Thomas Claburn");
    expect(cleanedHtml).not.toContain("forums.theregister.com");
    expect(cleanedHtml).not.toContain("Published Tue 03 Nov 2026");
    expect(cleanedHtml).not.toContain("Make us preferred on Google");
    expect(cleanedHtml).not.toContain("READ MORE");
    expect(cleanedHtml).not.toContain("theregister.com/tag/");
    expect(cleanedHtml).toContain(
      "The outputs of AI models are the result of a complex interplay between neurons, weights, training, and inference."
    );
  });

  it("strips The Register author headshots and inline bylines (Bug 09/11/2026)", () => {
    const rawMd = `Fixes are arriving faster than new bug reports for one major Linux project

![Image 4: Simon Sharwood, Reg APAC editor](https://image.theregister.com/5299461.webp?imageId=5299461&x=0.00&y=6.18&cropw=100.00&croph=66.89&width=360&height=360)Simon Sharwood[Simon Sharwood](https://www.theregister.com/author/simon-sharwood)APAC Editor
The worst of the patchpocalypse may be behind us, according to Linus Torvalds.`;

    const rawHtml = `<p>Fixes are arriving faster than new bug reports for one major Linux project</p>
<p><img src="https://image.theregister.com/5299461.webp?imageId=5299461&amp;x=0.00&amp;y=6.18&amp;cropw=100.00&amp;croph=66.89&amp;width=360&amp;height=360" alt="Image 4: Simon Sharwood, Reg APAC editor" referrerpolicy="no-referrer">Simon Sharwood<a href="https://www.theregister.com/author/simon-sharwood">Simon Sharwood</a>APAC Editor
The worst of the patchpocalypse may be behind us, according to Linus Torvalds.</p>`;

    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "Linus Torvalds sees signs AI-prompted patch flood has peaked"
    );
    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "Linus Torvalds sees signs AI-prompted patch flood has peaked"
    );

    expect(cleanedMd).not.toContain("Simon Sharwood");
    expect(cleanedMd).not.toContain("Reg APAC editor");
    expect(cleanedMd).not.toContain("APAC Editor");
    expect(cleanedMd).not.toContain("5299461.webp");
    expect(cleanedMd).toContain("The worst of the patchpocalypse may be behind us");

    expect(cleanedHtml).not.toContain("Simon Sharwood");
    expect(cleanedHtml).not.toContain("Reg APAC editor");
    expect(cleanedHtml).not.toContain("5299461.webp");
    expect(cleanedHtml).toContain("The worst of the patchpocalypse may be behind us");
  });

  it("identifies generic link text like 'Read More' or 'Continue reading' (Bug 05/11/2026)", () => {
    expect(isGenericTitle("Read More")).toBe(true);
    expect(isGenericTitle("read more")).toBe(true);
    expect(isGenericTitle("Read more ->")).toBe(true);
    expect(isGenericTitle("Continue reading")).toBe(true);
    expect(isGenericTitle("link")).toBe(true);
    expect(isGenericTitle("Click here")).toBe(true);
    expect(isGenericTitle("")).toBe(true);
    expect(isGenericTitle(null)).toBe(true);

    expect(isGenericTitle("Weight-Space Programming fiddles with nerd knobs")).toBe(false);
    expect(isGenericTitle("What’s happened to the global rules-based order?")).toBe(false);
  });

  it("strips The Register 'READ MORE' front matter variants (Bug 10/11/2026)", () => {
    const rawMd = `### READ MORE

*   [Windows 11 update tweaks Sticky Keys shortcut behavior](https://www.theregister.com/2026/11/08/sticky_keys_turn_off/)
*   [Microsoft addresses accessibility prompt complaints](https://www.theregister.com/2026/11/07/accessibility_complaints/)

After nearly thirty years of complaints from furious PC gamers who accidentally hit Shift five times, Microsoft is finally fixing Sticky Keys.`;

    const rawHtml = `<h3>READ MORE</h3>
<ul>
  <li><a href="https://www.theregister.com/2026/11/08/sticky_keys_turn_off/">Windows 11 update tweaks Sticky Keys shortcut behavior</a></li>
</ul>
<p>After nearly thirty years of complaints from furious PC gamers who accidentally hit Shift five times, Microsoft is finally fixing Sticky Keys.</p>`;

    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "Microsoft takes three decades to make Sticky Keys less sticky"
    );
    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "Microsoft takes three decades to make Sticky Keys less sticky"
    );

    expect(cleanedMd).not.toContain("READ MORE");
    expect(cleanedMd).not.toContain("Sticky Keys shortcut behavior");
    expect(cleanedMd).toContain("After nearly thirty years of complaints from furious PC gamers");

    expect(cleanedHtml).not.toContain("READ MORE");
    expect(cleanedHtml).not.toContain("Sticky Keys shortcut behavior");
    expect(cleanedHtml).toContain("After nearly thirty years of complaints from furious PC gamers");
  });

  it("strips author headshots and avatars universally across publishers (Bug 10/11/2026)", () => {
    const rawMd = `![Image 1: Author headshot of Alex](https://lavx.hu/assets/images/authors/alex-avatar.jpg)
Tech leaders often find themselves trapped in echo chambers of their own making.`;

    const rawHtml = `<p><img src="https://lavx.hu/assets/images/authors/alex-avatar.jpg" alt="Author headshot of Alex" /></p>
<p>Tech leaders often find themselves trapped in echo chambers of their own making.</p>`;

    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "AI echo chambers and sanity in tech leadership: Three case studies"
    );
    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "AI echo chambers and sanity in tech leadership: Three case studies"
    );

    expect(cleanedMd).not.toContain("alex-avatar.jpg");
    expect(cleanedMd).not.toContain("Author headshot");
    expect(cleanedMd).toContain("Tech leaders often find themselves trapped in echo chambers");

    expect(cleanedHtml).not.toContain("alex-avatar.jpg");
    expect(cleanedHtml).not.toContain("Author headshot");
    expect(cleanedHtml).toContain("Tech leaders often find themselves trapped in echo chambers");
  });

  it("strips Foreign Affairs issue dates, author bylines, audio toolbars, and action rows (Bug 12/11/2026 - The Luxury of Children)", () => {
    const rawMd = `November/December 2024
Published on October 22, 2024

Jesús Fernández-Villaverde

Audio: Listen to this article 14 min read

Share | Save | Print | Download

Children have transitioned from economic necessities into luxury goods in modern societies.

JESÚS FERNÁNDEZ-VILLAVERDE is Professor of Economics at the University of Pennsylvania.`;

    const rawHtml = `<div>
<p>November/December 2024</p>
<p>Published on October 22, 2024</p>
<p>Jesús Fernández-Villaverde</p>
<p>Audio: Listen to this article 14 min read</p>
<p><a href="#">Share</a> | <a href="#">Save</a> | <a href="#">Print</a></p>
<p>Children have transitioned from economic necessities into luxury goods in modern societies.</p>
</div>`;

    const cleanedMd = cleanArticleMarkdown(rawMd, "The Luxury of Children");
    const cleanedHtml = cleanArticleHtml(rawHtml, "The Luxury of Children");

    expect(cleanedMd).not.toContain("November/December 2024");
    expect(cleanedMd).not.toContain("Published on October 22");
    expect(cleanedMd).not.toContain("Jesús Fernández-Villaverde");
    expect(cleanedMd).not.toContain("Audio: Listen");
    expect(cleanedMd).not.toContain("Share | Save | Print");
    expect(cleanedMd).not.toContain("Professor of Economics at the University of Pennsylvania");
    expect(cleanedMd).toContain(
      "Children have transitioned from economic necessities into luxury goods in modern societies."
    );

    expect(cleanedHtml).not.toContain("November/December 2024");
    expect(cleanedHtml).not.toContain("Published on October 22");
    expect(cleanedHtml).not.toContain("Jesús Fernández-Villaverde");
    expect(cleanedHtml).not.toContain("Audio: Listen");
    expect(cleanedHtml).not.toContain("Share");
    expect(cleanedHtml).toContain(
      "Children have transitioned from economic necessities into luxury goods in modern societies."
    );
  });

  it("strips The Register bold/plain 'READ MORE' front matter with bulleted links (Bug 12/11/2026 - Sticky Keys)", () => {
    const rawMd = `**READ MORE:**

*   [Windows 11 update tweaks Sticky Keys shortcut behavior](https://www.theregister.com/2026/11/08/sticky_keys_turn_off/)
*   [Microsoft addresses accessibility prompt complaints](https://www.theregister.com/2026/11/07/accessibility_complaints/)

After nearly thirty years of complaints from furious PC gamers, Microsoft is finally fixing Sticky Keys.`;

    const rawHtml = `<p><strong>READ MORE:</strong></p>
<p><a href="https://www.theregister.com/2026/11/08/sticky_keys_turn_off/">Windows 11 update tweaks Sticky Keys shortcut behavior</a></p>
<p><a href="https://www.theregister.com/2026/11/07/accessibility_complaints/">Microsoft addresses accessibility prompt complaints</a></p>
<p>After nearly thirty years of complaints from furious PC gamers, Microsoft is finally fixing Sticky Keys.</p>`;

    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "Microsoft takes three decades to make Sticky Keys less sticky"
    );
    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "Microsoft takes three decades to make Sticky Keys less sticky"
    );

    expect(cleanedMd).not.toContain("READ MORE");
    expect(cleanedMd).not.toContain("Sticky Keys shortcut behavior");
    expect(cleanedMd).toContain("After nearly thirty years of complaints from furious PC gamers");

    expect(cleanedHtml).not.toContain("READ MORE");
    expect(cleanedHtml).not.toContain("Sticky Keys shortcut behavior");
    expect(cleanedHtml).toContain("After nearly thirty years of complaints from furious PC gamers");
  });

  it("repairs and strips corrupted Markdown/HTML tables at the top of The Register articles (Bug 12/11/2026 - United Airlines)", () => {
    const corruptedMd = `| *   #### [Ministers rejected NATS reimbursement plan before 2 | 000 UK flights were cancelled September 10 | 2026](https://www.theregister.com/public-sector/2026/09/10/ministers-rejected-nats-reimbursement-plan-before-2000-uk-flights-were-cancelled/5295529) |
| --- | --- | --- |
| *   #### [Amazon-branded plane in fatal accident at Miami Airport September 7 | 2026](https://www.theregister.com/on-prem/2026/09/07/amazon-branded-plane-in-fatal-accident-at-miami-airport/5294707) |  |
| *   #### [Google buys crashed airline Spirit’s data at auction | because AI August 18 | 2026](https://www.theregister.com/ai-and-ml/2026/08/18/google-buys-crashed-airline-spirits-data-at-auction-because-ai/5288962) |

United Airlines has become the latest company to slap restrictions on unauthorized third-party AI agents, warning that the bots could make unintended purchases.`;

    const corruptedHtml = `<table>
<thead>
<tr>
<th>*   #### [Ministers rejected NATS reimbursement plan before 2</th>
<th>000 UK flights were cancelled September 10</th>
<th>2026](<a href="https://www.theregister.com/public-sector/2026/09/10/ministers-rejected-nats-reimbursement-plan-before-2000-uk-flights-were-cancelled/5295529">https://www.theregister.com/public-sector/2026/09/10/ministers-rejected-nats-reimbursement-plan-before-2000-uk-flights-were-cancelled/5295529</a>)</th>
</tr>
</thead>
<tbody><tr>
<td>*   #### [Amazon-branded plane in fatal accident at Miami Airport September 7</td>
<td>2026](<a href="https://www.theregister.com/on-prem/2026/09/07/amazon-branded-plane-in-fatal-accident-at-miami-airport/5294707">https://www.theregister.com/on-prem/2026/09/07/amazon-branded-plane-in-fatal-accident-at-miami-airport/5294707</a>)</td>
<td></td>
</tr></tbody></table>
<p>United Airlines has become the latest company to slap restrictions on unauthorized third-party AI agents, warning that the bots could make unintended purchases.</p>`;

    const cleanedMd = cleanArticleMarkdown(
      corruptedMd,
      "United Airlines wants you to check in, not your chatbot"
    );
    const cleanedHtml = cleanArticleHtml(
      corruptedHtml,
      "United Airlines wants you to check in, not your chatbot"
    );

    expect(cleanedMd).not.toContain("| --- |");
    expect(cleanedMd).not.toContain("Ministers rejected NATS");
    expect(cleanedMd).not.toContain("Amazon-branded plane");
    expect(cleanedMd).toContain(
      "United Airlines has become the latest company to slap restrictions on unauthorized third-party AI agents"
    );

    expect(cleanedHtml).not.toContain("<table");
    expect(cleanedHtml).not.toContain("Ministers rejected NATS");
    expect(cleanedHtml).toContain(
      "United Airlines has become the latest company to slap restrictions on unauthorized third-party AI agents"
    );
  });

  it("does not convert bulleted prose lists with commas into Markdown tables and repairs previously corrupted bullet tables", () => {
    const bulletProse = `## Key takeaways

*   Multiple federal agencies updated their joint CISA advisory, warning that attackers manipulated operator displays.
*   The attackers scanned the internet for exposed PLCs, connected without authentication, and altered setpoints.
*   Defenders should enforce network segmentation, require multi-factor authentication, and monitor ICS protocols.`;

    const cleaned = cleanArticleMarkdown(
      bulletProse,
      "Federal Agencies Warn of Ongoing PLC Exploitation"
    );
    expect(cleaned).not.toContain("| --- |");
    expect(cleaned).toContain(
      "*   Multiple federal agencies updated their joint CISA advisory, warning that attackers manipulated operator displays."
    );

    const previouslyCorruptedBullets = `## Key takeaways

| *   Multiple federal agencies updated their joint CISA advisory | warning that attackers manipulated operator displays. |
| --- | --- |
| *   The attackers scanned the internet for exposed PLCs | connected without authentication. |`;

    const repaired = cleanArticleMarkdown(
      previouslyCorruptedBullets,
      "Federal Agencies Warn of Ongoing PLC Exploitation"
    );
    expect(repaired).not.toContain("| --- |");
    expect(repaired).toContain(
      "*   Multiple federal agencies updated their joint CISA advisory, warning that attackers manipulated operator displays."
    );
  });

  it("strips Foreign Affairs Topics & Regions, More by Author, and trailing promo card blocks", () => {
    const rawHtml = `<main id="content"><article><section><div><h2>Why the Baby Bust Is Making the World More Unequal</h2><p>Actual essay body paragraph about global fertility.</p><ul><li><a href="https://www.foreignaffairs.com/authors/jesus-fernandez-villaverde">More by Jesús Fernández-Villaverde</a></li></ul></div></section></article><div><p>Topics &amp; Regions:</p><ul><li><a href="https://www.foreignaffairs.com/regions/mexico">Mexico</a></li></ul></div><div><h3><a href="https://www.foreignaffairs.com/taiwan/recipe-disaster-taiwan-lissner-rapp-hooper">A Recipe for Disaster in Taiwan</a></h3><p><a href="https://www.foreignaffairs.com/taiwan/recipe-disaster-taiwan-lissner-rapp-hooper">Why the Risk of a Crisis Is Growing</a></p></div></main>`;

    const cleanedHtml = cleanArticleHtml(rawHtml, "The Luxury of Children");
    expect(cleanedHtml).toContain("Actual essay body paragraph about global fertility.");
    expect(cleanedHtml).not.toContain("Topics &amp; Regions:");
    expect(cleanedHtml).not.toContain("A Recipe for Disaster in Taiwan");
    expect(cleanedHtml).not.toContain("More by Jesús Fernández-Villaverde");

    const rawMd = `Actual essay body paragraph about global fertility.

*   [More by Jesús Fernández-Villaverde](https://www.foreignaffairs.com/authors/jesus-fernandez-villaverde)

Topics & Regions:
*   [Mexico](https://www.foreignaffairs.com/regions/mexico)

### [A Recipe for Disaster in Taiwan](https://www.foreignaffairs.com/taiwan/recipe-disaster-taiwan-lissner-rapp-hooper)

[Why the Risk of a Crisis Is Growing](https://www.foreignaffairs.com/taiwan/recipe-disaster-taiwan-lissner-rapp-hooper)

and [Mira Rapp-Hooper](https://www.foreignaffairs.com/authors/mira-rapp-hooper)

### [China’s AI Diplomacy Is Working](https://www.foreignaffairs.com/china/chinas-ai-diplomacy-working)

[And America Should Be Taking Notes](https://www.foreignaffairs.com/china/chinas-ai-diplomacy-working)`;

    const cleanedMd = cleanArticleMarkdown(rawMd, "The Luxury of Children");
    expect(cleanedMd).toContain("Actual essay body paragraph about global fertility.");
    expect(cleanedMd).not.toContain("Topics & Regions:");
    expect(cleanedMd).not.toContain("A Recipe for Disaster in Taiwan");
    expect(cleanedMd).not.toContain("China’s AI Diplomacy Is Working");
    expect(cleanedMd).not.toContain("More by Jesús Fernández-Villaverde");
  });

  it("strips tl;dr sec and newsletter sponsor sections and inline sponsored items in HTML and Markdown", () => {
    const rawMd = `## AppSec

Cyber Chaos Monkey tests resilience in production environments.

### Sponsor

**Secure Software Delivery Toolkit**

Ship fast without letting scanner noise set the agenda. Get 4 practical resources to benchmark your SDLC.

[Download the Toolkit](https://example.com/sponsor)

## Cloud Security

- [Top 10 AWS Security Research of 2026](https://example.com/aws) - Deep dive into IAM edge cases.
- [VendorX Cloud Scanner](https://example.com/vendorx) (Sponsor) - Automated compliance in 5 minutes.
- [Offsec Harness Index](https://example.com/offsec) - Benchmark of offensive security harnesses.`;

    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "[tl;dr sec] #355 - Cyber Chaos Monkey, Offsec Harness Index, Top 10 AWS Security Research of 2026"
    );
    expect(cleanedMd).toContain("Cyber Chaos Monkey tests resilience");
    expect(cleanedMd).toContain("Top 10 AWS Security Research of 2026");
    expect(cleanedMd).toContain("Offsec Harness Index");
    expect(cleanedMd).not.toContain("Secure Software Delivery Toolkit");
    expect(cleanedMd).not.toContain("Download the Toolkit");
    expect(cleanedMd).not.toContain("VendorX Cloud Scanner");

    const rawHtml = `<h2>AppSec</h2>
<p>Cyber Chaos Monkey tests resilience in production environments.</p>
<h3>Sponsor</h3>
<p><strong>Secure Software Delivery Toolkit</strong></p>
<p>Ship fast without letting scanner noise set the agenda.</p>
<h2>Cloud Security</h2>
<ul>
  <li><a href="https://example.com/aws">Top 10 AWS Security Research of 2026</a> - Deep dive into IAM edge cases.</li>
  <li><a href="https://example.com/vendorx">VendorX Cloud Scanner</a> (Sponsor) - Automated compliance in 5 minutes.</li>
  <li><a href="https://example.com/offsec">Offsec Harness Index</a> - Benchmark of offensive security harnesses.</li>
</ul>`;

    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "[tl;dr sec] #355 - Cyber Chaos Monkey, Offsec Harness Index, Top 10 AWS Security Research of 2026"
    );
    expect(cleanedHtml).toContain("Cyber Chaos Monkey tests resilience");
    expect(cleanedHtml).toContain("Top 10 AWS Security Research of 2026");
    expect(cleanedHtml).toContain("Offsec Harness Index");
    expect(cleanedHtml).not.toContain("Secure Software Delivery Toolkit");
    expect(cleanedHtml).not.toContain("VendorX Cloud Scanner");
  });

  it("cleanArticleTitle strips Labrador CMS span tags while preserving entities and comparisons", async () => {
    const { cleanArticleTitle } = await import("./decode");

    expect(
      cleanArticleTitle(
        '<span data-lab-text_size_desktop="44" class="t44">UK social security system</span> restores Universal Credit, but cyberattack recovery drags on'
      )
    ).toBe(
      "UK social security system restores Universal Credit, but cyberattack recovery drags on"
    );

    expect(
      cleanArticleTitle(
        'Network operator RETN sues US government, alleging ban relies on <span data-lab-font_weight_desktop="font-weight-bold" class="font-weight-bold m-font-weight-bold">REDACTED</span> and big mistakes'
      )
    ).toBe(
      "Network operator RETN sues US government, alleging ban relies on REDACTED and big mistakes"
    );

    expect(cleanArticleTitle("CrowdStrike Named a Leader &trade; with latency < 5ms")).toBe(
      "CrowdStrike Named a Leader ™ with latency < 5ms"
    );
  });

  it("strips Foreign Affairs inline newsletter signup block and repairs inline link spacing", () => {
    const rawHtml = `<p>There is little hope that they will agree to a binding treaty to pace AI development, at least right now.
Our editors’ top picks, delivered free to your inbox every Friday.</p>
<p>Sign Up</p>
<ul>
<li>Note that when you provide your email address, the <em>Foreign Affairs</em><a href="https://www.foreignaffairs.com/privacy-policy">Privacy Policy</a> and <a href="https://www.foreignaffairs.com/terms-use">Terms of Use</a> will apply to your newsletter subscription.</li>
</ul>
<p>The Register<a href="https://www.theregister.com/1">revealed</a> problems with <a href="https://example.com/api">API</a>s and (<a href="https://example.com/ref">source</a>).</p>
<p><em>Foreign Affairs</em><a href="https://www.foreignaffairs.com/1">reported</a>earlier today.</p>`;

    const cleanedHtml = cleanArticleHtml(rawHtml, "How to Slow the AI Race");
    expect(cleanedHtml).toContain("binding treaty to pace AI development, at least right now.");
    expect(cleanedHtml).not.toContain("Our editors’ top picks");
    expect(cleanedHtml).not.toContain("Sign Up");
    expect(cleanedHtml).not.toContain("Note that when you provide your email address");
    expect(cleanedHtml).toContain(
      'The Register <a href="https://www.theregister.com/1" target="_blank" rel="noopener noreferrer">revealed</a> problems'
    );
    expect(cleanedHtml).toContain('<a href="https://example.com/api" target="_blank" rel="noopener noreferrer">API</a>s');
    expect(cleanedHtml).toContain('(<a href="https://example.com/ref" target="_blank" rel="noopener noreferrer">source</a>)');
    expect(cleanedHtml).toContain(
      '<em>Foreign Affairs</em> <a href="https://www.foreignaffairs.com/1" target="_blank" rel="noopener noreferrer">reported</a> earlier today.'
    );

    const rawMd = `There is little hope that they will agree to a binding treaty to pace AI development, at least right now.
Our editors’ top picks, delivered free to your inbox every Friday.

Sign Up

* Note that when you provide your email address, the _Foreign Affairs_[Privacy Policy](https://www.foreignaffairs.com/privacy-policy) and [Terms of Use](https://www.foreignaffairs.com/terms-use) will apply to your newsletter subscription.

The Register[revealed](https://www.theregister.com/1)problems with [API](https://example.com/api)s and ([source](https://example.com/ref)).

_Foreign Affairs_[reported](https://www.foreignaffairs.com/1)earlier today.`;

    const cleanedMd = cleanArticleMarkdown(rawMd, "How to Slow the AI Race");
    expect(cleanedMd).toContain("binding treaty to pace AI development, at least right now.");
    expect(cleanedMd).not.toContain("Our editors’ top picks");
    expect(cleanedMd).not.toContain("Sign Up");
    expect(cleanedMd).not.toContain("Note that when you provide your email address");
    expect(cleanedMd).toContain("The Register [revealed](https://www.theregister.com/1) problems");
    expect(cleanedMd).toContain("[API](https://example.com/api)s");
    expect(cleanedMd).toContain("([source](https://example.com/ref))");
    expect(cleanedMd).toContain(
      "_Foreign Affairs_ [reported](https://www.foreignaffairs.com/1) earlier today."
    );
  });

  it("does not split <img> tags when alt contains '>' and repairs previously leaked img attributes (Bug 08/12/2026 - F1 in Abu Dhabi)", () => {
    const freshHtml = `<figure><div><p><a href="https://cdn.arstechnica.net/wp-content/uploads/2026/12/GettyImages-2308546496.jpg" target="_blank"><img width="1440" height="960" src="https://cdn.arstechnica.net/wp-content/uploads/2026/12/GettyImages-2308546496-1440x960.jpg" alt="ABU DHABI, UNITED ARAB EMIRATES - DECEMBER 06: <> during the F1 Grand Prix of Abu Dhabi." decoding="async" loading="lazy" srcset="https://cdn.arstechnica.net/wp-content/uploads/2026/12/GettyImages-2308546496-1440x960.jpg 1440w" sizes="auto, (max-width: 1440px) 100vw, 1440px"></a></p></div></figure>`;

    const cleanedFresh = cleanArticleHtml(
      freshHtml,
      "F1 in Abu Dhabi: Now no one has to drive these cars again"
    );
    expect(cleanedFresh).toContain('referrerpolicy="no-referrer"');
    expect(cleanedFresh).not.toContain('referrerpolicy=">');
    expect(cleanedFresh).not.toContain('"&gt;');
    expect(cleanedFresh).toMatch(/<img\b[^>]*referrerpolicy="no-referrer"[^>]*><\/a>/i);

    const previouslyCorruptedHtml = `<figure><div><p><a href="https://cdn.arstechnica.net/wp-content/uploads/2026/12/GettyImages-2308546496.jpg" target="_blank"><img width="1440" height="960" src="https://cdn.arstechnica.net/wp-content/uploads/2026/12/GettyImages-2308546496-1440x960.jpg" alt="ABU DHABI, UNITED ARAB EMIRATES - DECEMBER 06: &lt; referrerpolicy="> during the F1 Grand Prix of Abu Dhabi at Yas Marina Circuit. (Photo by Bryn Lennon via Getty Images)" decoding="async" loading="lazy" srcset="https://cdn.arstechnica.net/wp-content/uploads/2026/12/GettyImages-2308546496-1440x960.jpg 1440w" sizes="auto, (max-width: 1440px) 100vw, 1440px"&gt;</a></p></div></figure>`;

    const repaired = cleanArticleHtml(
      previouslyCorruptedHtml,
      "F1 in Abu Dhabi: Now no one has to drive these cars again"
    );
    expect(repaired).toContain('referrerpolicy="no-referrer"');
    expect(repaired).not.toContain('referrerpolicy=">');
    expect(repaired).not.toContain('"&gt;');
    expect(repaired).toMatch(/<img\b[^>]*referrerpolicy="no-referrer"[^>]*><\/a>/i);

    const ncscCorruptedHtml = `<p><img src="https://substackcdn.com/image/fetch/pumpkin.jpg" class="sizing-normal" alt="Text: Patches aren't just for pumpkins. &lt;/p referrerpolicy="><p>Image: A carved pumpkin." title="Text: Patches aren't just for pumpkins. </p><p>Image: A carved pumpkin."&gt;</p>`;
    const repairedNcsc = cleanArticleHtml(
      ncscCorruptedHtml,
      "CTO at NCSC Summary: week ending November 1st"
    );
    expect(repairedNcsc).toContain('referrerpolicy="no-referrer"');
    expect(repairedNcsc).not.toContain('referrerpolicy=">');
    expect(repairedNcsc).not.toContain('"&gt;');
  });

  it("strips Wiz / vendor Sign in and Get a demo navigation and footer CTA blocks (Bug 21/12/2026 - Gemini Titanium)", () => {
    const rawHtml = `<div><div><div><ul><li><a href="https://app.wiz.io/login" rel="noopener noreferrer" target="_blank">Sign in</a></li></ul><a href="/demo?cta_source=blog&amp;cta_page=/blog/ai-cyber-incident-trends-data&amp;cta_placement=nav" rel="noopener noreferrer">Get a demo</a></div></div><article><p>Wiz Research collaborated with Google DeepMind to train Gemini Titanium, a frontier cybersecurity model.</p></article><div><h2>Ready to see Wiz in action?</h2><a href="/demo" rel="noopener noreferrer">Get a demo</a><a href="/demo" rel="noopener noreferrer"><span>Get a demo</span><span></span></a></div></div>`;
    const cleanedHtml = cleanArticleHtml(
      rawHtml,
      "Collaborating with Google DeepMind on Gemini Titanium, a frontier cybersecurity model"
    );
    expect(cleanedHtml).toContain("Wiz Research collaborated with Google DeepMind");
    expect(cleanedHtml.toLowerCase()).not.toContain("sign in");
    expect(cleanedHtml.toLowerCase()).not.toContain("get a demo");
    expect(cleanedHtml.toLowerCase()).not.toContain("ready to see wiz in action");

    const rawMd = `- [Sign in](https://app.wiz.io/login)
 [Get a demo](/demo?cta_source=blog&cta_page=/blog/ai-cyber-incident-trends-data&cta_placement=nav)

Wiz Research collaborated with Google DeepMind to train Gemini Titanium, a frontier cybersecurity model.

## Ready to see Wiz in action?

[Get a demo](/demo)  [Get a demo](/demo)`;
    const cleanedMd = cleanArticleMarkdown(
      rawMd,
      "Collaborating with Google DeepMind on Gemini Titanium, a frontier cybersecurity model"
    );
    expect(cleanedMd).toContain("Wiz Research collaborated with Google DeepMind");
    expect(cleanedMd.toLowerCase()).not.toContain("sign in");
    expect(cleanedMd.toLowerCase()).not.toContain("get a demo");
    expect(cleanedMd.toLowerCase()).not.toContain("ready to see wiz in action");
  });

  it("preserves external links with target=_blank and rel=noopener noreferrer (Bug 23/12/2026 - Wednesday assorted links)", () => {
    const rawHtml = `<p>1. <a href="https://www.journals.uchicago.edu/doi/abs/10.1086/745464">Does using AI in recruitment favor women?</a></p>
<p>2. <a href='https://cepr.org/voxeu/columns/tariffs-investment-and-missing-trade-collapse'>Tariffs and the missing trade collapse?</a></p>`;
    const cleaned = cleanArticleHtml(rawHtml, "Wednesday assorted links");
    expect(cleaned).toContain(
      '<a href="https://www.journals.uchicago.edu/doi/abs/10.1086/745464" target="_blank" rel="noopener noreferrer">Does using AI in recruitment favor women?</a>'
    );
    expect(cleaned).toContain(
      '<a href="https://cepr.org/voxeu/columns/tariffs-investment-and-missing-trade-collapse" target="_blank" rel="noopener noreferrer">Tariffs and the missing trade collapse?</a>'
    );
  });

  it("strips Marginal Revolution navigation menu lists from Jina fallback output (Bug 24/12/2026 - Santa)", () => {
    const rawHtml = `<ul>
<li><a href="https://marginalrevolution.com/about">About Marginal Revolution</a></li>
<li><a href="https://marginalrevolution.com/ai-archive/">Archive</a></li>
<li><a href="https://marginalrevolution.com/books">Our Books</a></li>
<li><a href="https://marginalrevolution.com/our-textbook">Our Textbook: Modern Principles of Economics</a></li>
</ul>
<p>Actual essay about Santa.</p>`;
    const cleanedHtml = cleanArticleHtml(rawHtml, "Santa: An Interesting Perspective");
    expect(cleanedHtml).toContain("Actual essay about Santa.");
    expect(cleanedHtml).not.toContain("About Marginal Revolution");
    expect(cleanedHtml).not.toContain("Our Textbook");

    const rawMd = `- [About Marginal Revolution](https://marginalrevolution.com/about)
- [Archive](https://marginalrevolution.com/ai-archive/)
- [Our Books](https://marginalrevolution.com/books)

Actual essay about Santa.`;
    const cleanedMd = cleanArticleMarkdown(rawMd, "Santa: An Interesting Perspective");
    expect(cleanedMd).toContain("Actual essay about Santa.");
    expect(cleanedMd).not.toContain("About Marginal Revolution");
  });

  it("strips srcless broken images and Foreign Affairs Print/Save/More-by front matter (Bug 24/12/2026 - Russia)", () => {
    const rawHtml = `<figure><img alt="A cemetery near Moscow" height="420" width="630"><figcaption>A cemetery</figcaption></figure><div><a href="/subscribe">Print</a><a href="/user/login?destination=/ukraine/foo">Save</a></div><p>Plenty of Russian elites privately want the war to end.</p><img alt="Valid" src="https://example.com/valid.jpg">`;
    const cleanedHtml = cleanArticleHtml(rawHtml, "Russia’s Endless Conflict With the West");
    expect(cleanedHtml).toContain("Plenty of Russian elites privately want the war to end.");
    expect(cleanedHtml).toContain("https://example.com/valid.jpg");
    expect(cleanedHtml).not.toContain("A cemetery near Moscow");
    expect(cleanedHtml).not.toContain(">Print<");
    expect(cleanedHtml).not.toContain(">Save<");

    const rawMd = `- [More by Tatiana Stanovaya](/authors/tatiana-stanovaya)\n\n[Print](/subscribe)\n\n[Save](/user/login?destination=/ukraine/foo)\n\nPlenty of Russian elites privately want the war to end.`;
    const cleanedMd = cleanArticleMarkdown(rawMd, "Russia’s Endless Conflict With the West");
    expect(cleanedMd).toContain("Plenty of Russian elites privately want the war to end.");
    expect(cleanedMd).not.toContain("More by Tatiana Stanovaya");
    expect(cleanedMd).not.toContain("[Print](");
    expect(cleanedMd).not.toContain("[Save](");
  });

  it("strips ByteByteGo nested-link sponsored blocks, decodes Cloudflare /_image proxies, and cleans Register bylines (v2.2.7)", () => {
    const bbgHtml = `<article><div><h2><a href="https://go.bytebytego.com/antigravity_122226">Build with Gemini in Google Antigravity. (Sponsored)</a></h2><div><figure><a href="https://go.bytebytego.com/antigravity_122226"><img src="https://substackcdn.com/ad.png" alt=""></a></figure></div><p>Google Antigravity is made for how you ship. <em>Rate Limits and Terms apply.</em></p><p><a href="https://go.bytebytego.com/antigravity_122226">Try Google Antigravity</a></p><p>Model merging is a process by which you can create a new model by combining weights.</p></div></article>`;
    const bbgClean = cleanArticleHtml(bbgHtml, "How To Make A Stronger Model");
    expect(bbgClean).not.toContain("Google Antigravity");
    expect(bbgClean).toContain("Model merging is a process");

    const cfHtml = `<img src="/_image?href=https%3A%2F%2Fblog.cloudflare.com%2F_emdash%2Fapi%2Fmedia%2Ffile%2Fabc.png&amp;w=1999"><p>Real article body.</p>`;
    const cfClean = cleanArticleHtml(cfHtml, "Lessons from the front lines");
    expect(cfClean).toContain(`src="https://blog.cloudflare.com/_emdash/api/media/file/abc.png"`);
    expect(cfClean).not.toContain("/_image?href=");

    const regHtml = `<article><div><a href="/tag/os%20platforms"><p>os platforms</p></a><p>Bliss, bloom ... or just boom</p><div><div><div><div><span>Richard Speed</span><a href="/author/richard-speed"><span>Richard</span><span>Speed</span></a><span>MICROSOFT ECOSYSTEM REPORTER</span></div></div></div></div></div><div><p>Microsoft closed out 2026 with a year-end message to Windows Insiders.</p></div></article>`;
    const regClean = cleanArticleHtml(regHtml, "Microsoft summons the ghost of Windows XP");
    expect(regClean).not.toContain("os platforms");
    expect(regClean).not.toContain("MICROSOFT ECOSYSTEM REPORTER");
    expect(regClean).toContain("Microsoft closed out 2026");
  });

  it("strips podcast subscribe badges, Medium byline mastheads, comment permalinks, and Atlantic skip nav (v2.2.11)", () => {
    const podcastHtml = `<p>Weekly update notes from Oslo.</p><p><a href="https://podcasts.apple.com/podcast/id123"><img src="https://example.com/apple-podcasts-badge.png" alt="Listen on Apple Podcasts"></a></p><p><a href="https://open.spotify.com/show/abc123"><img src="https://example.com/sp.png" alt="Listen on Spotify"></a></p><p><img src="https://example.com/spotify-architecture.png" alt="Spotify engineering diagram"></p>`;
    const pcClean = cleanArticleHtml(podcastHtml, "Weekly Update 535");
    expect(pcClean).not.toContain("Listen on Apple Podcasts");
    expect(pcClean).not.toContain("Listen on Spotify");
    expect(pcClean).toContain("Spotify engineering diagram");
    expect(pcClean).toContain("Weekly update notes from Oslo.");

    const podcastMd = `Weekly update notes from Oslo.\n\n[![Listen on Apple Podcasts](https://example.com/ap.png)](https://podcasts.apple.com/podcast/id123)\n\n![Spotify engineering diagram](https://example.com/spotify-architecture.png)`;
    const pcMdClean = cleanArticleMarkdown(podcastMd, "Weekly Update 535");
    expect(pcMdClean).not.toContain("Listen on Apple Podcasts");
    expect(pcMdClean).toContain("Spotify engineering diagram");

    const netflixHtml = `<div><a href="https://netflixtechblog.medium.com/?source=post_page---byline--68e747e53371"><img alt="Netflix TechBlog" height="32" src="https://miro.medium.com/v2/resize:fill:64:64/icon.png"></a><a href="https://netflixtechblog.medium.com/?source=post_page---byline--68e747e53371">Netflix Technology Blog</a><p>13 min read2 hours ago</p><p>--</p><p>By: Gerard Taylor, George Pesmazoglou</p><p>Everything in Netflix Ads today hangs off a chain of relationships.</p></div>`;
    const nfClean = cleanArticleHtml(netflixHtml, "Building a Real-Time Ads Entity Graph");
    expect(nfClean).not.toContain("source=post_page---byline");
    expect(nfClean).not.toContain("13 min read2 hours ago");
    expect(nfClean).not.toContain("<p>--</p>");
    expect(nfClean).toContain("By: Gerard Taylor");
    expect(nfClean).toContain("Everything in Netflix Ads");

    const permMd = `Great post.\n\n[#](https://marginalrevolution.com/post.html?commentID=161097823 "Permalink to this comment")\n\nNext paragraph.`;
    const permClean = cleanArticleMarkdown(permMd, "Monday assorted links");
    expect(permClean).not.toContain("commentID=161097823");
    expect(permClean).toContain("Great post.");

    const atlMd = `[Skip to content](https://www.theatlantic.com/international/2026/12/foo/#main-content) ## Site Navigation\n\nActual Atlantic article body paragraph with substantive prose.`;
    const atlMdClean = cleanArticleMarkdown(atlMd, "Netanyahu’s Violent Gamble");
    expect(atlMdClean).not.toContain("Skip to content");
    expect(atlMdClean).not.toContain("Site Navigation");
    expect(atlMdClean).toContain("Actual Atlantic article body");
  });

  it("strips leading The Register /tag/ links without wiping the article body", () => {
    const leadingTagMd = `[floppy](https://www.theregister.com/tag/floppy) [retro](https://www.theregister.com/tag/retro)\n\n${"A tech support engineer constructed a towering wall of vintage floppy disks to hide his desk from his manager. ".repeat(6)}`;
    const cleanedMd = cleanArticleMarkdown(
      leadingTagMd,
      "Tech support chap built The Great Wall of Floppy Disks"
    );
    expect(cleanedMd).not.toContain("theregister.com/tag/");
    expect(cleanedMd).toContain("towering wall of vintage floppy disks");

    const leadingTagHtml = `<p><a href="https://www.theregister.com/tag/floppy">floppy</a> <a href="https://www.theregister.com/tag/retro">retro</a></p><p>${"A tech support engineer constructed a towering wall of vintage floppy disks to hide his desk from his manager. ".repeat(6)}</p>`;
    const cleanedHtml = cleanArticleHtml(
      leadingTagHtml,
      "Tech support chap built The Great Wall of Floppy Disks"
    );
    expect(cleanedHtml).not.toContain("theregister.com/tag/");
    expect(cleanedHtml).toContain("towering wall of vintage floppy disks");
  });

  it("unwraps Outlook SafeLinks and repairs multiline Markdown links", () => {
    const safeUrl =
      'https://nam11.safelinks.protection.outlook.com/?url=https%3A%2F%2Fchazen.wisc.edu%2Fcollection%2F123&data=05%7C02%7C&sdata=abc%3D&reserved=0';
    const rawMd = `<blockquote>From 6.3 Astra... responding to pics of [the elevator grille](${safeUrl} "Original URL: https://chazen.wisc.edu/collection/123\n\nClick or tap if you trust this link."):</blockquote>`;
    const cleanedMd = cleanArticleMarkdown(rawMd);
    expect(cleanedMd).toContain("[the elevator grille](https://chazen.wisc.edu/collection/123)");
    expect(cleanedMd).not.toContain("safelinks.protection.outlook.com");
    expect(cleanedMd).not.toContain("Click or tap if you trust this link");

    const rawHtml = `<blockquote><p>From 6.3 Astra... responding to pics of [the elevator grille](${safeUrl.replace(/&/g, "&amp;")} "Original URL: https://chazen.wisc.edu/collection/123<br>Click or tap if you trust this link."):</p><p><a href="${safeUrl.replace(/&/g, "&amp;")}" title="Original URL: https://chazen.wisc.edu/collection/123. Click or tap if you trust this link.">Direct link</a></p></blockquote>`;
    const cleanedHtml = cleanArticleHtml(rawHtml);
    expect(cleanedHtml).toContain(
      '<a href="https://chazen.wisc.edu/collection/123" target="_blank" rel="noopener noreferrer">the elevator grille</a>'
    );
    expect(cleanedHtml).toContain(
      '<a href="https://chazen.wisc.edu/collection/123" target="_blank" rel="noopener noreferrer">Direct link</a>'
    );
    expect(cleanedHtml).not.toContain("safelinks.protection.outlook.com");
    expect(cleanedHtml).not.toContain("Click or tap if you trust this link");
  });

  it("expands collapsed single-line Markdown pipe tables in Markdown and HTML", () => {
    const collapsed =
      "| Construction category | Approximate original cost | | --- | ---: | | Structural iron | $134,050 | | Ornamental iron | $70,000 | | Entire building | $1,131,555 |";

    const cleanedMd = cleanArticleMarkdown(collapsed);
    expect(cleanedMd).toContain("| Construction category | Approximate original cost |");
    expect(cleanedMd).toContain("\n| --- | ---: |\n");
    expect(cleanedMd).toContain("\n| Structural iron | $134,050 |\n");

    const cleanedHtml = cleanArticleHtml(`<p>${collapsed}</p>`);
    expect(cleanedHtml).toContain("<table>");
    expect(cleanedHtml).toContain("<th>Construction category</th>");
    expect(cleanedHtml).toContain("<td>$1,131,555</td>");
    expect(cleanedHtml).not.toContain("| --- |");
  });

  it("strips Unit 42 metadata, Tags lists, Share links, and UI icon SVGs while keeping diagrams", () => {
    const rawHtml = `<p><a href="https://unit42.paloaltonetworks.com/category/malware/">Malware</a></p>
<p>Related Products</p>
<p>By:</p>
<p><a href="https://unit42.paloaltonetworks.com/author/lotan-sery/">Lotan Sery</a></p>
<p>Published: December 15, 2026</p>
<p>Tags:</p>
<ul><li><a href="https://unit42.paloaltonetworks.com/tag/c2/">C2</a></li><li><a href="https://unit42.paloaltonetworks.com/tag/dll/">DLL</a></li></ul>
<p><img src="https://unit42.paloaltonetworks.com/wp-content/themes/u42/assets/icons/download.svg" alt="Download"></p>
<p><img src="https://unit42.paloaltonetworks.com/wp-content/themes/u42/assets/icons/print.svg" alt="Print"></p>
<p><a href="#share">Share</a></p>
<p><img src="https://unit42.paloaltonetworks.com/wp-content/uploads/2026/12/attack-flow.svg" alt="Attack flow architecture diagram"></p>
<h2>Executive Summary</h2>
<p>Sixteen malicious Open VSX extensions abused Ethereum smart contracts as C2.</p>`;

    const cleaned = cleanArticleHtml(
      rawHtml,
      "Blockchain-Powered Malware: How 16 Open VSX Extensions Turned Ethereum into C2"
    );
    expect(cleaned).not.toContain("Related Products");
    expect(cleaned).not.toContain("Lotan Sery");
    expect(cleaned).not.toContain("Published: December 15, 2026");
    expect(cleaned).not.toContain("Tags:");
    expect(cleaned).not.toContain("download.svg");
    expect(cleaned).not.toContain("print.svg");
    expect(cleaned).not.toContain(">Share<");
    expect(cleaned).toContain("attack-flow.svg");
    expect(cleaned).toContain("Executive Summary");
    expect(cleaned).toContain("Sixteen malicious Open VSX extensions");
  });

  it("strips Check Point Research CATEGORIES sidebar block", () => {
    const rawHtml = `<h3>CATEGORIES</h3>
<ul>
  <li><a href="https://research.checkpoint.com/category/ai-research/">AI Research 25</a></li>
  <li><a href="https://research.checkpoint.com/category/android-malware/">Android Malware 23</a></li>
  <li><a href="https://research.checkpoint.com/category/artificial-intelligence/">Artificial Intelligence 6</a></li>
  <li><a href="https://research.checkpoint.com/category/chatgpt/">ChatGPT 3</a></li>
</ul>
<h2>One Exploit, Many Actors</h2>
<p>Within 34 hours of disclosure, multiple threat actors exploited CVE-2026-142748 against IIS servers.</p>`;

    const cleanedHtml = cleanArticleHtml(rawHtml);
    expect(cleanedHtml).not.toContain("CATEGORIES");
    expect(cleanedHtml).not.toContain("AI Research 25");
    expect(cleanedHtml).toContain("multiple threat actors exploited CVE-2026-142748");

    const rawMd = `CATEGORIES

* [AI Research 25](https://research.checkpoint.com/category/ai-research/)

* [Android Malware 23](https://research.checkpoint.com/category/android-malware/)

* [Artificial Intelligence 6](https://research.checkpoint.com/category/artificial-intelligence/)

* [ChatGPT 3](https://research.checkpoint.com/category/chatgpt/)

Within 34 hours of disclosure, multiple threat actors exploited CVE-2026-142748 against IIS servers.`;

    const cleanedMd = cleanArticleMarkdown(rawMd);
    expect(cleanedMd).not.toContain("CATEGORIES");
    expect(cleanedMd).not.toContain("AI Research 25");
    expect(cleanedMd).toContain("multiple threat actors exploited CVE-2026-142748");
  });

  it("strips The Atlantic Ethyca cookie notice + Site Navigation mega-menu before H1 (v2.2.13)", () => {
    const rawMd = `We use cookies and similar technologies to serve you interest-based ads.

Data Sales, Sharing, and Targeted Advertising

- [x] On

[Consent powered by Ethyca](https://www.ethyca.com/janus)

## Site Navigation

* [Ideas](https://www.theatlantic.com/ideas/)
* [Global](https://www.theatlantic.com/international/)

# The Pro-Netanyahu Mobs Are Sending a Message to Trump

Actual article body paragraph.`;

    const cleanedMd = cleanArticleMarkdown(rawMd);
    expect(cleanedMd).not.toContain("Ethyca");
    expect(cleanedMd).not.toContain("Site Navigation");
    expect(cleanedMd).toContain("# The Pro-Netanyahu Mobs Are Sending a Message to Trump");
    expect(cleanedMd).toContain("Actual article body paragraph.");

    const rawHtml = `<h2>Site Navigation</h2><ul><li><a href="https://www.theatlantic.com/ideas/">Ideas</a></li></ul><h1>The Pro-Netanyahu Mobs Are Sending a Message to Trump</h1><p>Actual article body paragraph.</p>`;
    const cleanedHtml = cleanArticleHtml(rawHtml);
    expect(cleanedHtml).not.toContain("Site Navigation");
    expect(cleanedHtml).toContain("Actual article body paragraph.");
  });

  it("strips Squarespace announcement bar and Open Menu Close Menu nav before H1 (v2.2.13)", () => {
    const rawMd = `LOOKING FOR A PHOTOGRAPHY PRESENT IDEA THIS CHRISTMAS?

Open Menu Close Menu

[Cart (0)](https://edinburghphotographyworkshop.com/cart)

# Make 2027 Your Best Photography Year: 7 Resolutions That Work

Looking for photography New Year's resolutions for 2027?`;

    const cleanedMd = cleanArticleMarkdown(rawMd);
    expect(cleanedMd).not.toContain("Open Menu Close Menu");
    expect(cleanedMd).not.toContain("Cart (0)");
    expect(cleanedMd).toContain("Make 2027 Your Best Photography Year");
    expect(cleanedMd).toContain("New Year's resolutions for 2027");
  });
});
