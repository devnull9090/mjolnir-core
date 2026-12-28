/**
 * Report a mod to the moderators.
 *
 * Worth having on both surfaces for the same reason: the person best placed
 * to notice that a mod is malware, stolen or simply broken is whoever just
 * installed it, and that is more often the launcher than the website.
 */
import { useState } from "react";

import type { ReportReason, ReportSubject } from "../types";
import { useHub, useHubText } from "./context";
import { AlertIcon } from "./icons";
import { ActionButton, ErrorNote } from "./primitives";
import { Select } from "./Select";

export function ReportButton({
  subjectType = "mod",
  subjectId,
  label,
}: {
  subjectType?: ReportSubject;
  subjectId: string;
  label?: string;
}) {
  const { t } = useHubText();
  const { client, user, signIn } = useHub();
  const modReasons: { value: ReportReason; label: string }[] = [
    { value: "malware", label: t("kit.report.unsafe", "Malicious or unsafe") },
    { value: "stolen", label: t("kit.report.stolen", "Stolen work") },
    { value: "broken", label: t("kit.report.broken", "Broken or crashes the game") },
    { value: "nsfw", label: t("kit.report.nsfw", "Unmarked adult content") },
    { value: "spam", label: t("kit.report.spam", "Spam") },
    { value: "other", label: t("kit.report.other", "Something else") },
  ];

  /** A profile is only words and links, so "crashes the game" has no place. */
  const profileReasons: typeof modReasons = [
    { value: "nsfw", label: t("kit.report.offensive", "Offensive or adult content") },
    { value: "stolen", label: t("kit.report.impersonation", "Pretending to be someone else") },
    { value: "malware", label: t("kit.report.link", "Unsafe link") },
    { value: "spam", label: t("kit.report.spam", "Spam") },
    { value: "other", label: t("kit.report.other", "Something else") },
  ];

  const reasons = subjectType === "user" ? profileReasons : modReasons;
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState<ReportReason>(subjectType === "user" ? "nsfw" : "broken");
  const [detail, setDetail] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (done) {
    return (
      <span className="text-xs text-[var(--mj-text-dim)]">
        {t("kit.report.thanks", "Reported — thank you. A moderator will look.")}
      </span>
    );
  }

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => (user ? setOpen(true) : signIn())}
        className="inline-flex items-center gap-1 text-xs text-[var(--mj-text-dim)] hover:text-[var(--mj-red)] cursor-pointer [@media(pointer:coarse)]:min-h-9"
        title={user ? undefined : t("kit.report.login", "Sign in to report")}
      >
        <AlertIcon className="w-3.5 h-3.5" />
        {label ?? t("kit.report.title", "Report")}
      </button>
    );
  }

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await client.reportContent(subjectType, subjectId, reason, detail.trim());
      setDone(true);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--mj-border)] p-3 space-y-2 max-w-md">
      <p className="text-xs font-semibold text-[var(--mj-text)]">{t("kit.report.question", "What is wrong with this?")}</p>
      <Select
        value={reason}
        onChange={setReason}
        options={reasons}
        ariaLabel={t("kit.report.reason", "Reason")}
        size="sm"
        className="w-full"
      />
      <textarea
        value={detail}
        onChange={(e) => setDetail(e.target.value)}
        rows={3}
        maxLength={2000}
        placeholder={t("kit.report.hint", "Anything that helps a moderator check quickly — what you saw, and when.")}
        className="w-full px-2 py-1.5 text-sm rounded-lg bg-[var(--mj-bg)] border border-[var(--mj-border)] text-[var(--mj-text)] placeholder:text-[var(--mj-text-dim)] focus:border-[var(--mj-gold)]/60 focus:outline-none"
      />
      {error && <ErrorNote>{error}</ErrorNote>}
      <div className="flex gap-2">
        <ActionButton size="sm" tone="danger" onClick={() => void submit()} disabled={busy}>
          {t("kit.report.send", "Send report")}
        </ActionButton>
        <ActionButton size="sm" tone="neutral" onClick={() => setOpen(false)}>
          {t("kit.cancel", "Cancel")}
        </ActionButton>
      </div>
    </div>
  );
}
