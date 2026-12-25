/**
 * The form for your own bio and links, the same on the website and in the
 * launcher. It checks with the rules the API uses (../profile), so a link it
 * accepts is one the server will save.
 */
import { useId, useState, type FormEvent } from "react";

import { HubError } from "../client";
import {
  BIO_MAX,
  cleanBio,
  LINK_INPUT_MAX,
  parseHandle,
  PLATFORM_IDS,
  PLATFORMS,
  type PlatformId,
  type ProfileLinksPatch,
} from "../profile";
import type { ProfileAbout, ProfileAboutPatch } from "../types";
import { useHub } from "./context";
import { ActionButton, ErrorNote } from "./primitives";
import { PlatformIcon } from "./ProfileLinkList";

const FIELD =
  "w-full rounded-lg border bg-[var(--mj-bg)] px-3 py-2 text-sm text-[var(--mj-text)] placeholder:text-[var(--mj-text-dim)] focus:border-[var(--mj-gold)]/60 focus:outline-none";

export function ProfileEditor({
  about,
  onSaved,
  onCancel,
}: {
  about: ProfileAbout;
  onSaved: (about: ProfileAbout) => void;
  onCancel: () => void;
}) {
  const { client, signIn, openProfile, openUrl } = useHub();
  const id = useId();
  const saved = (p: PlatformId) => about.links?.find((l) => l.platform === p)?.handle ?? "";
  const [bio, setBio] = useState(about.bio ?? "");
  const [handles, setHandles] = useState(
    () => Object.fromEntries(PLATFORM_IDS.map((p) => [p, saved(p)])) as Record<PlatformId, string>,
  );
  const [errors, setErrors] = useState<Partial<Record<PlatformId, string>>>({});
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ message: string; needsAuth: boolean } | null>(null);

  /**
   * Turns a pasted address into its handle on leaving the field. Mistakes wait
   * for Save: a message appearing here would move the button out from under
   * the very click that left the field.
   */
  const settle = (p: PlatformId) => {
    const parsed = parseHandle(p, handles[p]);
    if ("handle" in parsed) setHandles((h) => ({ ...h, [p]: parsed.handle ?? "" }));
  };

  /**
   * Without losing the draft: the launcher signs in over this form, but the
   * website would leave the page, so there it happens in another tab.
   */
  const signInAgain = () => (openProfile ? signIn() : openUrl(client.signInUrl("/account")));

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const links: ProfileLinksPatch = {};
    const wrong: typeof errors = {};
    for (const p of PLATFORM_IDS) {
      const parsed = parseHandle(p, handles[p]);
      if ("error" in parsed) wrong[p] = parsed.error;
      else if ((parsed.handle ?? "") !== saved(p)) links[p] = parsed.handle;
    }
    setErrors(wrong);
    const first = PLATFORM_IDS.find((p) => wrong[p]);
    if (first) {
      document.getElementById(`${id}-${first}`)?.focus();
      return;
    }
    // Only what changed here, so a form opened before an edit somewhere else
    // does not undo it.
    const patch: ProfileAboutPatch = { links };
    const tidied = cleanBio(bio) || null;
    if (tidied !== (about.bio ?? null)) patch.bio = tidied;
    setBusy(true);
    setFailure(null);
    try {
      onSaved(await client.updateMyProfile(patch));
    } catch (e) {
      const needsAuth = e instanceof HubError && e.needsAuth;
      setFailure({
        message: needsAuth
          ? "Your sign-in cannot edit your profile. Sign in again, then save."
          : e instanceof Error
            ? e.message
            : String(e),
        needsAuth,
      });
      setBusy(false);
    }
  };

  return (
    <form
      onSubmit={(e) => void submit(e)}
      aria-label="Edit your profile"
      className="basis-full space-y-5 rounded-xl border border-[var(--mj-border)] bg-[var(--mj-surface)] p-4 sm:p-5"
    >
      <div>
        <div className="mb-1.5 flex items-baseline justify-between gap-3">
          <label htmlFor={`${id}-bio`} className="text-sm font-semibold text-[var(--mj-text)]">
            Bio
          </label>
          <span id={`${id}-count`} className="text-xs tabular-nums text-[var(--mj-text-dim)]">
            {bio.length} / {BIO_MAX}
          </span>
        </div>
        <textarea
          id={`${id}-bio`}
          autoFocus
          rows={4}
          maxLength={BIO_MAX}
          value={bio}
          onChange={(e) => setBio(e.target.value)}
          placeholder="A few words about you"
          aria-describedby={`${id}-count`}
          className={`${FIELD} resize-y border-[var(--mj-border)]`}
        />
      </div>

      <fieldset>
        <legend className="text-sm font-semibold text-[var(--mj-text)]">Links</legend>
        <p className="mb-3 mt-0.5 text-xs text-[var(--mj-text-dim)]">
          Type your name on each, or paste the address of your profile. Everyone can see these.
        </p>
        <div className="grid gap-3 sm:grid-cols-2">
          {PLATFORM_IDS.map((p) => (
            <div key={p}>
              <label
                htmlFor={`${id}-${p}`}
                className="mb-1 flex items-center gap-2 text-xs font-medium text-[var(--mj-text-muted)]"
              >
                <PlatformIcon platform={p} className="size-3.5" />
                {PLATFORMS[p].label}
              </label>
              <input
                id={`${id}-${p}`}
                type="text"
                value={handles[p]}
                onChange={(e) => {
                  setHandles((h) => ({ ...h, [p]: e.target.value }));
                  setErrors((x) => ({ ...x, [p]: undefined }));
                }}
                onBlur={() => settle(p)}
                maxLength={LINK_INPUT_MAX}
                placeholder={PLATFORMS[p].placeholder}
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                aria-invalid={errors[p] ? true : undefined}
                aria-describedby={errors[p] ? `${id}-${p}-error` : undefined}
                className={`${FIELD} ${errors[p] ? "border-[var(--mj-red)]/60" : "border-[var(--mj-border)]"}`}
              />
              {errors[p] && (
                <p id={`${id}-${p}-error`} role="alert" className="mt-1 text-xs text-[var(--mj-red)]">
                  {errors[p]}
                </p>
              )}
            </div>
          ))}
        </div>
      </fieldset>

      {failure && <ErrorNote>{failure.message}</ErrorNote>}
      <div className="flex flex-wrap gap-2">
        <ActionButton type="submit" disabled={busy}>
          {busy ? "Saving…" : "Save"}
        </ActionButton>
        <ActionButton tone="neutral" onClick={onCancel} disabled={busy}>
          Cancel
        </ActionButton>
        {failure?.needsAuth && (
          <ActionButton tone="neutral" onClick={signInAgain}>
            Sign in again
          </ActionButton>
        )}
      </div>
    </form>
  );
}
