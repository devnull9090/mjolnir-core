# MJOLNIR Hub

The mod and multiplayer platform at **[mjolnircore.com](https://mjolnircore.com)** — mod and
map pages, releases, ratings, comments, moderation, the public games list and match history, the
blog and changelogs, and the open API that third-party tools integrate against.

Next.js on **Cloudflare Workers** via OpenNext, with D1 for data and R2 for archives and media.
The API is a [Hono](https://hono.dev) app mounted under a Next catch-all route
(`src/app/api/v1/[[...route]]/route.ts`), which is what lets one set of Zod schemas produce
request validation, response types and the OpenAPI document at once.

> **Next.js version note:** this repo pins a Next release whose APIs and conventions differ from
> what most references describe. Read the relevant guide in `node_modules/next/dist/docs/` before
> writing app code.

## Layout

| Path | What it is |
|---|---|
| `src/app` | Routes and pages (mods, maps, looks, games, matches, players, tools, blog, changelog, download, moderation, …). `api/v1/[[...route]]` mounts the Hono API, beside plain route handlers for `api/changelog`, `api/releases/latest` and `api/tools/latest`; `docs/` renders the guides, notes, tag and console references, research pages and the API reference. |
| `src/lib/api` | The API itself — one module per area (`publish`, `community`, `account`, `device`, `moderation`, `maps`, `lobby`, `matches`, `players`, `looks`, `crashes`, `benches`, `scan`, …), plus `app.ts`, which assembles them and serves the mod listing and detail routes itself. |
| `src/kit` | Community UI (mod cards, ratings, comments, galleries) and the API client, shared with the launcher (and, for the changelog dialog, the tag editor) **as source** through a bundler alias. See [`src/kit/README.md`](src/kit/README.md). |
| `src/generated` | Snapshots built from outside the Next project — the repo's `docs/`, `changelog/` and `blog/`, the tag definition corpus and the Blam console reference. Never edit by hand; `pnpm sync` writes them, along with the search indexes and doc images under `public/`. |
| `migrations/` | Numbered, forward-only D1 migrations. The schema's only source of truth. |
| `public/openapi.json` | The exported spec, checked in so CI can diff against it. |

## Running it

```bash
pnpm install
pnpm db:migrate      # apply migrations to the local D1
pnpm dev             # syncs docs, defs, changelog and blog, then starts Next
```

Discord sign-in needs `DISCORD_CLIENT_ID`, `DISCORD_CLIENT_SECRET` and `JWT_SECRET`: copy
`.dev.vars.example` to `.dev.vars` (git-ignored) and fill them in. In production they are GitHub
Actions secrets that `deploy-hub.yml` uploads to the Worker. Set the account that receives the
admin role at sign-in through the `SUPER_ADMIN_DISCORD_ID` secret. The deployment binds it as
`HUB_ADMIN_ACCOUNT`. Keep public settings such as `SITE_URL` and `REQUIRE_SIGNED_UPLOADS`
in `wrangler.jsonc`. A production upload requires an author signature.

`pnpm dev` runs `pnpm sync` first, which regenerates `src/generated/` from `../docs`, `../defs`,
`../changelog` and `../blog`. That is why editing a repo doc shows up on the site without
touching this package.

What the site publishes, and in which section of `/docs`, is `../docs/site.json`. Every Markdown
file in `docs/` has to be in one of its sections or under its `repoOnly`, and the sync fails
otherwise, so a new doc is placed on the site or kept off it on purpose. A relative link in a
published doc goes to the note or guide route when its target is published, and to the file on
GitHub otherwise (`resolveHref` in `src/app/docs/_components/Markdown.tsx`), so a link to a
repo-only doc leaves the site rather than 404ing.

Docs search has two layers. The sync cuts every published doc into chunks, one per heading, and
writes `public/docs-search.json`; the palette (`src/app/docs/_components/DocsSearch.tsx`, Ctrl K)
fetches it once and ranks keywords in the browser (`src/lib/docs-search.ts`), together with the
tag and console indexes. A question is also sent to `GET /api/v1/docs/search`, which embeds it
with Workers AI and returns the nearest chunks from a Vectorize index (`src/lib/api/docs-search.ts`);
the palette merges the two rankings. The index is filled by `POST /api/v1/docs/search/sync`, which
`deploy-hub.yml` calls after each deploy. Neither binding connects under `pnpm dev`, where search
is keywords alone; `MJ_REMOTE_BINDINGS=1 pnpm dev` connects them, for someone signed in to the
Cloudflare account. That is the production index, `mjolnir-docs`: there is no other, so a sync
run from a local build replaces what the live site searches until the next deploy syncs it back.

To exercise the Workers runtime rather than the Next dev server — bindings, the real R2 and D1
behaviour — build and preview:

```bash
pnpm preview         # opennextjs build, then wrangler dev
```

## The API

### Forge packs

`/forge` lists community releases with a validated Forge model inventory;
`GET /api/v1/mods?forge=1` exposes the same filter. Publish through the existing
mod/release/archive flow with `type: "content"` and a `forge_pack` block in
`mjolnir.json`:

```json
{
  "schema_version": 1,
  "name": "My Forge Pack",
  "version": "1.0.0",
  "type": "content",
  "forge_pack": {
    "schema_version": 1,
    "id": "my-forge-pack",
    "blocks": [{
      "id": "platform_4x4",
      "name": "Platform 4 × 4",
      "tag": "objects\\mjolnir\\forge\\my-forge-pack\\platform_4x4",
      "category": "platform",
      "dimensions_m": [4, 4, 0.5],
      "snap_m": 0.5
    }]
  }
}
```

The pack ID must equal the Hub slug, and each block tag must be exactly
`objects\mjolnir\forge\<pack-id>\<block-id>`. Inventories contain 1–256 distinct
block IDs. Dimensions and optional grid spacing are positive metres. The
existing container, signature and executable-file checks still apply; source
`.blend` files and generator scripts belong in a source repository, not in the
install archive. Inventory validation checks the declaration, not the shape or
collision of the cooked models, which need an in-game check.

Migration `0024_forge_packs.sql` stores the inventory on its immutable release.
`GET /api/v1/releases/{id}/forge-pack` returns it together with the release hash
and dependencies; pending, rejected, yanked and hidden content is not exposed.
Map manifests declare required packs in the existing `deps` array, for example
`{"slug":"my-forge-pack","range":"=1.0.0"}`. The launcher resolves those
dependencies through the regular download and integrity checks.

### Looks

A look is a set of armor pieces and weapon skins from the game's own tables, held as tag names
([`docs/armory.md`](../docs/armory.md)). `/api/v1/looks` stores, lists and shares them; the game
publishes with the `looks:write` scope, which linked launcher keys carry. A look's name and pieces
are up at once, its picture after a moderator approves it. Migration `0033_looks.sql` holds the
tables. `src/generated/looks-catalog.json`, when present, gives the pieces the game's own names;
without it they are read out of the tags.

### Profiles

People write a short bio and link their accounts elsewhere on their own profile, from the website or
the launcher. `PATCH /api/v1/account/profile` saves them with the `profile:write` scope, which linked
launcher keys carry. They go public at once; a report reaches the ordinary queue, where a moderator
can empty them. Migration `0036_user_profiles.sql` holds the columns, and the rules are in
[`src/kit/profile.ts`](src/kit/profile.ts). Names and avatars still come from Discord only.

### General API

Open by design: reads need no authentication, CORS is `*`, and the spec is generated from the
implementation rather than written alongside it.

- **[`/docs/api`](https://mjolnircore.com/docs/api)** — the reference, rendered with Scalar
- **[`/api/v1/openapi.json`](https://mjolnircore.com/api/v1/openapi.json)** — the spec itself

**After any API change, re-export the spec:**

```bash
pnpm openapi:export
```

CI runs `pnpm openapi:check`, which re-exports and then `git diff --exit-code`s
`public/openapi.json`. A change that skips the export fails the build — that check is the whole
reason the published spec can be trusted.

Auth comes in three shapes, described in full in
[`../docs/hub_architecture.md`](../docs/hub_architecture.md) §7:

- **Humans** — Discord OAuth → short-lived JWT in an `HttpOnly` cookie.
- **Tools** — API keys, `Authorization: Bearer mjc_…`, hash-stored, scoped and revocable.
- **Desktop clients** — device pairing, a supervised way of minting one of those keys. Approval
  needs a cookie session, so a key can never mint another key.

## Checks

CI (the `hub` job in [`ci.yml`](../.github/workflows/ci.yml)) runs these, and each runs locally:

```bash
pnpm lint
pnpm typecheck
pnpm openapi:check          # spec matches the code
pnpm sync:check             # committed sync output matches what pnpm sync writes
```

Run the route suite and verify signing locally.

```bash
pnpm test                   # upload, review, download and match routes against every migration
pnpm conformance:signing    # TS signature verification agrees with the Rust mjolnir-sign crate (needs cargo)
```

`conformance:signing` is the one worth understanding. `.mjolnir` archives are signed in Rust, by
the tag editor and by `mjolnir map pack --sign`, and verified both by the launcher (Rust) and by
the hub (TypeScript). The check generates a fixture from the Rust crate and verifies it with the
TypeScript implementation, so the two cannot drift into disagreeing about what a valid signature
is.

## Deploying

Keep both upload and diagnostic buckets private with no public domain or development URL.
Only the Hub needs access to diagnostic reports. The download Worker reads approved records
from D1 before opening the corresponding object, including range requests. To update it, run
`pnpm test` followed by `pnpm exec wrangler deploy --config wrangler.downloads.jsonc`
from this directory. Deploy the download Worker before releasing a new storage layout.

Use the current packer to publish cooked content. It expands supported storage blocks before
signing, so both the author and the Hub can inspect every member. Rebuild if an upload contains
local paths, editor attribution, embedded location data or an unsupported container. Remove
personal details visible in screenshots and video before uploading. Automated checks inspect
metadata and encoded text and cannot determine what a picture or a recording depicts.

```bash
pnpm db:migrate:prod        # apply migrations to the deployed D1 first
pnpm deploy
```

[`deploy-hub.yml`](../.github/workflows/deploy-hub.yml) runs the deploy on every push to `main`
that touches `hub/**` or a source the build snapshots into the site (`docs/**` among them; the
workflow's `paths` lists them all), or when run by hand, and uploads the Discord and JWT secrets.
It does not apply migrations: run `pnpm db:migrate:prod` yourself before a change that needs a
new one reaches `main`.

## Further reading

- [`../docs/hub_architecture.md`](../docs/hub_architecture.md) — why the platform is shaped this
  way: the trust tiers, the chunk-ID conflict index, the API design, and what has shipped
- [`../docs/mjolnir_format.md`](../docs/mjolnir_format.md) — the archive format the scanner validates
- [`../docs/mod_signing_design.md`](../docs/mod_signing_design.md) — what author signatures do and
  do not defend against
