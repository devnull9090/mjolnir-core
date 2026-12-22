# Check files before sharing

Run the checks in your working copy before pushing to a public branch. A CI
job can stop a release or merge, but it runs after Git has received the files.

1. Save a private copy of your project outside the files you plan to share.
   Use project-relative imports, clear editor author and machine metadata,
   then cook or export a clean copy. Keep logs, crash dumps and debug symbols
   out of the package.
2. Review the images, audio, credits, player names, bookmarks and descriptive
   text yourself. Pattern checks cannot identify every person or recognize
   information visible in a screenshot or heard in a recording.
3. Run the checks below with Python 3.14 or newer. Check both the source
   files and the final archives. Use 7-Zip for Windows installers and
   `dpkg-deb` and `rpm2cpio` for Linux packages.

```sh
python scripts/check-privacy.py --staged
python scripts/check-privacy.py --tracked
python scripts/check-privacy.py --artifact dist
```

The errors contain a category and a short hash of the path. To identify
a file locally, run the artifact check on a single candidate. Keep original
matches out of public issues and build logs. Set `MJOLNIR_PRIVATE_TERMS`
locally to additional terms separated by a vertical bar. Never commit that list.

## Local Git checks

Add the following line to a trusted pre-push hook in this checkout. It reads
Git's proposed ref updates on standard input, including intermediate commits
and annotated tags. If another hook already reads this input, pass a copy of
the same lines to both checks and stop on either failure.

```sh
python -I scripts/check-privacy.py --root . --pre-push || exit 1
```

Keep a current local copy of `origin/main` for new branches. For a manual
review of a branch before its first push, run the following from Git Bash.

```sh
git fetch --no-tags origin main
python scripts/check-privacy.py --tracked --base "$(git merge-base HEAD origin/main)"
```

## Build and publish

- Run `python scripts/build-paths.py -- cargo build --release -p blam-cli`
  for a distributable CLI. Use the same wrapper on native builds. Start with
  a clean build directory when changing compiler or packaging settings.
- To remove optional metadata from a rendered PNG, JPEG or single-part EXR,
  run `node scripts/strip-render-metadata.mjs input.png output.png`. Check
  the result visually, particularly the orientation of photos. Regenerate
  any receipts that contain the file hash.
- Use the current CLI or Tag Editor for signed Hub packages. The map packer
  makes cooked content readable to the Hub scanner before ZIP compression.
  A failed inspection requires a new export. Editing a signed submission
  would change its contents and invalidate the signature.
- Uploads awaiting checks and diagnostic reports belong in private storage.
  Only the approved object for a published version should be downloadable.
  A new storage route or publishing tool needs the same checks before use.
- Theater keeps automatic replay sharing off by default. The uploaded copy
  omits local recorder details. The public match still includes player names,
  in-game identifiers and bookmarks.

The release jobs check inputs and packages before publication. Keep a flagged
release unpublished while you review the source and rebuild affected assets.

## Runtime releases

The runtime workflow checks the staging tree before signing and checks the ZIP
again before publishing. To repeat both checks from the assembly directory, run

```sh
python scripts/check-privacy.py --artifact stage manifest.json
python scripts/check-privacy.py --artifact dist
```

For the reviewed build of UE4SS, the checker recognizes the upstream GitHub
runner paths, an icon label and a C++ symbol that resemble workstation data.
This applies only to the exact SHA-256 and release path of each reviewed DLL
in `stage/` or at the expected path inside `runtime.zip`. Explicit private
terms still apply. The scanner never edits shipped bytes.

When upgrading UE4SS, update `runtime/ue4ss.lock.json` and run both checks.
Changing the upstream pin does not approve new binaries for an exception.
If a new build triggers a false positive, inspect the exact matches in private
before updating `UE4SS_PINS` and the matching literals in `scripts/check-privacy.py`.
Keep the exception specific to that build. Run the privacy tests with
`python -m unittest discover -s scripts -p test_privacy.py`.
