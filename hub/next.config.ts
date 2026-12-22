import { existsSync, readFileSync } from "node:fs";
import type { NextConfig } from "next";
import { initOpenNextCloudflareForDev } from "@opennextjs/cloudflare";

// Makes getCloudflareContext() work under `next dev`: bindings come from
// wrangler.jsonc (local D1/R2 simulations) and secrets from .dev.vars.
//
// Workers AI and Vectorize have no local simulation. Left to its default,
// wrangler opens a remote session for them at startup, and `next dev` then
// fails for anyone not signed in to the Cloudflare account. So they stay
// unconnected here: docs search answers by keyword alone, as it does when the
// bindings are missing. MJ_REMOTE_BINDINGS=1 connects them to the real index.
initOpenNextCloudflareForDev({ remoteBindings: process.env.MJ_REMOTE_BINDINGS === "1" });

// The game's names for armor and weapon skins, when they have been generated
// (src/lib/look-names.ts reads them back). Not an import, so that a checkout
// without the file still builds.
const looksCatalog = "src/generated/looks-catalog.json";

const nextConfig: NextConfig = {
  env: existsSync(looksCatalog)
    ? { LOOKS_CATALOG: JSON.stringify(JSON.parse(readFileSync(looksCatalog, "utf8"))) }
    : {},
  async headers() {
    return [
      {
        // The sitemap lists mods out of D1, so it cannot be prerendered and
        // is now built per request. This puts the edge cache in front of it:
        // a crawler's fetch costs two D1 reads an hour, not two per hit.
        source: "/sitemap.xml",
        headers: [
          {
            key: "Cache-Control",
            value: "public, max-age=0, s-maxage=3600, stale-while-revalidate=86400",
          },
        ],
      },
    ];
  },
};

export default nextConfig;
