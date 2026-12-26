import { describe, expect, it } from "bun:test";
import { JSDOM } from "jsdom";
import {
  extractXkcdComicFromDom,
  isStubOrBlocked,
  stripBoilerplateFromDocument,
} from "./readability-extractor";

describe("extractXkcdComicFromDom", () => {
  it("extracts the #comic img, title, and hover figcaption from xkcd pages", () => {
    const html = `<!DOCTYPE html><html><head><title>xkcd: Internet Friends</title></head><body>
      <div id="ctitle">Internet Friends</div>
      <div id="comic">
        <img src="//imgs.xkcd.com/comics/internet_friends.png" title="We met on a forum about ice sheets." alt="Internet Friends" />
      </div>
      <div id="bottom">RSS Feed - Atom Feed - Comics I enjoy: Three Word Phrase, SMBC</div>
    </body></html>`;
    const dom = new JSDOM(html, { url: "https://xkcd.com/3000/" });
    const extracted = extractXkcdComicFromDom(dom.window.document, "https://xkcd.com/3000/");

    expect(extracted).not.toBeNull();
    expect(extracted!.title).toBe("Internet Friends");
    expect(extracted!.siteName).toBe("xkcd");
    expect(extracted!.contentHtml).toContain("https://imgs.xkcd.com/comics/internet_friends.png");
    expect(extracted!.contentHtml).toContain("We met on a forum about ice sheets.");
    expect(extracted!.contentHtml).toContain("<figcaption");
    expect(extracted!.contentHtml).not.toContain("Comics I enjoy");
    expect(extracted!.contentMarkdown).toContain(
      "![Internet Friends](https://imgs.xkcd.com/comics/internet_friends.png)"
    );
    expect(extracted!.contentMarkdown).toContain("> We met on a forum about ice sheets.");
  });

  it("returns null for non-xkcd URLs", () => {
    const dom = new JSDOM(`<div id="comic"><img src="https://example.com/a.png" /></div>`);
    expect(extractXkcdComicFromDom(dom.window.document, "https://example.com/post")).toBeNull();
  });
});

describe("stripBoilerplateFromDocument", () => {
  it("unconditionally removes comments, sidebars, footers, and share chrome even when > 600 chars", () => {
    const longFiller = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(20);
    const html = `<!DOCTYPE html><html><body>
      <article><p>Real article body content lives here.</p></article>
      <div id="comments">${longFiller}</div>
      <div class="widget_categories">${longFiller}</div>
      <div class="elementor-location-footer">${longFiller}</div>
      <div class="related-products">${longFiller}</div>
      <div class="share-button-group">${longFiller}</div>
    </body></html>`;
    const dom = new JSDOM(html);
    const doc = dom.window.document;

    stripBoilerplateFromDocument(doc);

    expect(doc.querySelector("article")?.textContent).toContain("Real article body content");
    expect(doc.querySelector("#comments")).toBeNull();
    expect(doc.querySelector(".widget_categories")).toBeNull();
    expect(doc.querySelector(".elementor-location-footer")).toBeNull();
    expect(doc.querySelector(".related-products")).toBeNull();
    expect(doc.querySelector(".share-button-group")).toBeNull();
  });
});

describe("isStubOrBlocked", () => {
  it("rejects footer-only extractions (e.g. Privacy Notice + Terms & Conditions + Tripadvisor)", () => {
    const footerText =
      "contact@edinburghphotographyworkshop.com Tel: 07977 035847 Privacy Notice Terms & Conditions Tripadvisor FAQ's " +
      "Photography workshops in Edinburgh Scotland. ".repeat(18);
    expect(footerText.length).toBeGreaterThan(600);
    expect(footerText.length).toBeLessThan(1200);
    expect(
      isStubOrBlocked(
        "Has the New York Times really banned Photoshop?",
        footerText,
        footerText.length,
        "https://edinburghphotographyworkshop.com/blog/ny-times-photoshop/"
      )
    ).toBe(true);
  });

  it("rejects comments-only and category-sidebar extractions", () => {
    const commentsText =
      "print Comments Ian 2026-12-15 12:59:59 Sounds like Indonesia is at a crossroads. Respond " +
      "Great discussion about economics and policy. ".repeat(15);
    expect(
      isStubOrBlocked(
        "Tuesday assorted links",
        commentsText,
        commentsText.length,
        "https://marginalrevolution.com/marginalrevolution/2026/12/tuesday-assorted-links.html"
      )
    ).toBe(true);

    const checkpointSidebar =
      "CATEGORIES AI Research 25 Android Malware 23 Check Point Research Publications 489 " +
      "Cloud Security 1 Crypto 3 Data Analysis 0 ".repeat(15);
    expect(checkpointSidebar.length).toBeGreaterThan(600);
    expect(checkpointSidebar.length).toBeLessThan(1200);
    expect(
      isStubOrBlocked(
        "One Exploit, Many Actors",
        checkpointSidebar,
        checkpointSidebar.length,
        "https://research.checkpoint.com/2026/one-exploit-many-actors/"
      )
    ).toBe(true);
  });
});
