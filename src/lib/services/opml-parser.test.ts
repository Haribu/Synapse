import { describe, expect, test } from "bun:test";
import { parseOPML } from "@/lib/services/opml-parser";

describe("parseOPML", () => {
  test("parses flat and nested category OPML outlines", () => {
    const xml = `<?xml version="1.0" encoding="UTF-8"?>
      <opml version="2.0">
        <body>
          <outline text="Tech" title="Tech">
            <outline type="rss" text="Example Blog" title="Example Blog" xmlUrl="https://example.com/rss.xml" htmlUrl="https://example.com" />
          </outline>
          <outline type="rss" text="Root Feed" xmlUrl="https://root.example.org/atom.xml" />
        </body>
      </opml>`;
    const feeds = parseOPML(xml);
    expect(feeds.length).toBe(2);
    expect(feeds[0].xmlUrl).toBe("https://example.com/rss.xml");
    expect(feeds[0].category).toBe("Tech");
    expect(feeds[1].xmlUrl).toBe("https://root.example.org/atom.xml");
  });

  test("skips outlines without xmlUrl and handles empty OPML cleanly", () => {
    const xml = `<opml version="2.0"><body><outline text="Empty Folder" /></body></opml>`;
    expect(parseOPML(xml)).toEqual([]);
  });
});
