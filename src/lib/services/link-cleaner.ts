export function cleanUrl(rawUrl: string): string {
  try {
    const url = new URL(rawUrl);
    const trackingParams = new Set([
      "utm_source",
      "utm_medium",
      "utm_campaign",
      "utm_term",
      "utm_content",
      "utm_cid",
      "utm_reader",
      "utm_id",
      "ref",
      "ref_src",
      "ref_url",
      "fbclid",
      "gclid",
      "dclid",
      "msclkid",
      "mc_cid",
      "mc_eid",
      "source",
      "affiliate",
      "_hsenc",
      "_hsmi",
      "r",
      "publication_id",
      "post_id",
      "igshid",
      "si",
      "spm",
      "vero_id",
      "oly_enc_id",
      "oly_anon_id",
      "ck_subscriber_id",
      "_bhlid",
      "mkt_tok",
    ]);

    for (const key of Array.from(url.searchParams.keys())) {
      const lower = key.toLowerCase();
      if (trackingParams.has(lower) || lower.startsWith("utm_")) {
        url.searchParams.delete(key);
      }
    }

    // Normalize path by removing trailing slash (unless path is just '/')
    if (url.pathname.length > 1 && url.pathname.endsWith("/")) {
      url.pathname = url.pathname.replace(/\/+$/, "");
    }

    return url.toString();
  } catch {
    return rawUrl;
  }
}
