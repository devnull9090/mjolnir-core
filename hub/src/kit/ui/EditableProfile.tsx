/**
 * <ProfileSummary> as both apps show it: your own profile has an Edit button
 * that opens the form in place, anyone else's can be reported.
 *
 * Mount it with a key of the account's id, so an edit in progress does not
 * follow you to the next profile. `onSaved` is for a host that caches the
 * profile it passed in.
 */
import { useState } from "react";

import type { ProfileAbout, UserProfile } from "../types";
import { useHub, useHubText } from "./context";
import { ActionButton } from "./primitives";
import { ProfileEditor } from "./ProfileEditor";
import { ProfileSummary } from "./ProfileSummary";
import { ReportButton } from "./ReportButton";

export function EditableProfile({ profile, onSaved }: { profile: UserProfile; onSaved?: () => void }) {
  const { user: me, ready, openProfile, openUrl } = useHub();
  const text = useHubText();
  const { t } = text;
  const [editing, setEditing] = useState(false);
  // Set once the form has closed, when focus goes back to the button.
  const [closed, setClosed] = useState<"saved" | "cancelled" | null>(null);
  const [saved, setSaved] = useState<ProfileAbout | null>(null);

  const user = { ...profile.user, ...saved };
  const mine = me?.id === user.id;
  const empty = !user.bio && !user.links?.length;

  return (
    <ProfileSummary
      text={text}
      profile={{ ...profile, user }}
      // An app with its own way to open a profile is not a web page (UserLink).
      onOpenUrl={openProfile ? openUrl : undefined}
      // Not before we know who is looking: until then your own profile would
      // offer to report you.
      actions={
        !ready ? null : mine ? (
          <>
            <span role="status" className="sr-only">
              {!editing && closed === "saved" ? t("kit.profile.saved", "Profile saved") : ""}
            </span>
            {!editing && (
              <ActionButton tone="neutral" size="sm" autoFocus={closed !== null} onClick={() => setEditing(true)}>
                {empty ? t("kit.profile.add", "Add a bio and links") : t("kit.profile.edit", "Edit profile")}
              </ActionButton>
            )}
          </>
        ) : (
          !empty && <ReportButton subjectType="user" subjectId={user.id} label={t("kit.profile.report", "Report profile")} />
        )
      }
      editor={
        mine && editing ? (
          <ProfileEditor
            about={user}
            onSaved={(about) => {
              setSaved(about);
              setClosed("saved");
              setEditing(false);
              onSaved?.();
            }}
            onCancel={() => {
              setClosed("cancelled");
              setEditing(false);
            }}
          />
        ) : undefined
      }
    />
  );
}
