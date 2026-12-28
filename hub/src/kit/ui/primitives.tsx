/** The small pieces every other shared component is built out of. */
import { useHubText } from "./context";
import type { ReactNode } from "react";
import { useState } from "react";

import { AlertIcon, ShieldIcon, StarIcon } from "./icons";

export type Tone = "neutral" | "gold" | "green" | "red" | "amber" | "blue";

const TONE_CLASS: Record<Tone, string> = {
  neutral: "bg-[var(--mj-surface-hover)] text-[var(--mj-text)]",
  gold: "bg-[var(--mj-gold)]/15 text-[var(--mj-gold)]",
  green: "bg-[var(--mj-green)]/15 text-[var(--mj-green)]",
  red: "bg-[var(--mj-red)]/15 text-[var(--mj-red)]",
  amber: "bg-[var(--mj-amber)]/15 text-[var(--mj-amber)]",
  blue: "bg-[var(--mj-blue)]/15 text-[var(--mj-blue)]",
};

export function Badge({
  tone = "neutral",
  title,
  className = "",
  children,
}: {
  tone?: Tone;
  title?: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span
      title={title}
      className={`inline-flex items-center gap-1 shrink-0 rounded px-1.5 py-0.5 text-[11px] font-medium ${TONE_CLASS[tone]} ${className}`}
    >
      {children}
    </span>
  );
}

/**
 * Something with an explanation behind it. A mouse reads the explanation as
 * a tooltip; a tap (or Enter) opens it as a line of text underneath, because
 * a touch screen has no hover. In a wrapping flex row that line takes the
 * full width.
 */
export function Explain({
  tip,
  className = "",
  children,
}: {
  tip: string;
  className?: string;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        title={tip}
        aria-expanded={open}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((v) => !v);
        }}
        className={`inline-flex shrink-0 items-center cursor-help text-left ${className}`}
      >
        {children}
      </button>
      {open && (
        <span
          role="note"
          className="block w-full basis-full whitespace-normal break-words text-left text-[11px] font-normal normal-case tracking-normal text-[var(--mj-text-muted)]"
        >
          {tip}
        </span>
      )}
    </>
  );
}

/**
 * Trust tier as a badge. `content` mods are inert data anyone may upload;
 * `script` and `native` execute and therefore only ever come from the
 * signed, reviewed set — worth saying on every card that shows one.
 */
export function TypeBadge({ type }: { type: "content" | "script" | "native" }) {
  const { t } = useHubText();
  if (type === "content") {
    return (
      <Badge tone="neutral" title={t("kit.badge.data_title", "Game data only — scanned at upload, cannot execute code.")}>
        {t("kit.badge.data", "data")}
      </Badge>
    );
  }
  return (
    <Badge
      tone="blue"
      title={t("kit.badge.code_title", "Executes code. Ships only from the reviewed, Ed25519-signed mjolnir-core set.")}
    >
      <ShieldIcon className="w-3 h-3" />
      {type === "script" ? t("kit.badge.script", "signed script") : t("kit.badge.native", "signed native")}
    </Badge>
  );
}

/** Verification state of something already on disk. */
export function VerifiedBadge({ ok, detail }: { ok: boolean; detail: string }) {
  const { t } = useHubText();
  return ok ? (
    <Badge tone="green" title={detail}>
      <ShieldIcon className="w-3 h-3" />
      {t("kit.badge.verified", "verified")}
    </Badge>
  ) : (
    <Badge tone="red" title={detail}>
      <AlertIcon className="w-3 h-3" />
      {t("kit.badge.unverified", "unverified")}
    </Badge>
  );
}

export function Stars({
  value,
  count,
  size = "sm",
}: {
  value: number | null;
  count?: number;
  size?: "sm" | "md";
}) {
  const { locale, t } = useHubText();
  const px = size === "sm" ? "w-3.5 h-3.5" : "w-4 h-4";
  if (value === null || count === 0) {
    return <span className="text-xs text-[var(--mj-text-dim)]">{t("kit.rating.none", "No ratings yet")}</span>;
  }
  return (
    <span className="inline-flex items-center gap-1 text-xs text-[var(--mj-text-muted)]">
      <StarIcon filled className={`${px} text-[var(--mj-gold)]`} />
      {locale === "en" ? value.toFixed(1) : value.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 })}
      {count !== undefined && <span className="text-[var(--mj-text-dim)]">({count})</span>}
    </span>
  );
}

/** Click-to-rate row; hovering previews the score it would set. */
export function StarPicker({
  value,
  onRate,
  disabled = false,
}: {
  value: number | null;
  onRate: (score: number) => void;
  disabled?: boolean;
}) {
  const { plural } = useHubText();
  const [hover, setHover] = useState(0);
  return (
    <div className="flex gap-1 [@media(pointer:coarse)]:-mx-2 [@media(pointer:coarse)]:gap-0" onMouseLeave={() => setHover(0)}>
      {[1, 2, 3, 4, 5].map((s) => (
        <button
          key={s}
          type="button"
          disabled={disabled}
          aria-label={plural("kit.rating.stars", s, "{count} star", "{count} stars")}
          aria-pressed={value === s}
          onMouseEnter={() => setHover(s)}
          onFocus={() => setHover(s)}
          onClick={() => onRate(s)}
          className="disabled:opacity-40 cursor-pointer [@media(pointer:coarse)]:p-2"
        >
          <StarIcon
            filled={s <= (hover || value || 0)}
            className={`w-5 h-5 transition-colors ${
              s <= (hover || value || 0)
                ? "text-[var(--mj-gold)]"
                : "text-[var(--mj-text-dim)]"
            }`}
          />
        </button>
      ))}
    </div>
  );
}

export function Spinner({ className = "w-4 h-4" }: { className?: string }) {
  const { t } = useHubText();
  return (
    <span
      role="status"
      aria-label={t("kit.loading", "Loading")}
      className={`inline-block rounded-full border-2 border-[var(--mj-text-dim)] border-t-transparent animate-spin ${className}`}
    />
  );
}

export function ErrorNote({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 rounded-lg border border-[var(--mj-red)]/40 bg-[var(--mj-red)]/10 px-3 py-2 text-sm text-[var(--mj-red)]">
      <AlertIcon className="w-4 h-4 shrink-0 mt-0.5" />
      <span className="min-w-0">{children}</span>
    </p>
  );
}

/** The one button style shared surfaces use, so actions match everywhere. */
export function ActionButton({
  onClick,
  disabled,
  tone = "gold",
  size = "md",
  title,
  type = "button",
  autoFocus,
  children,
}: {
  onClick?: () => void;
  disabled?: boolean;
  tone?: "gold" | "neutral" | "danger";
  size?: "sm" | "md";
  title?: string;
  type?: "button" | "submit";
  autoFocus?: boolean;
  children: ReactNode;
}) {
  const tones = {
    gold: "border-[var(--mj-gold)]/40 bg-[var(--mj-gold)]/5 text-[var(--mj-gold)] hover:bg-[var(--mj-gold)]/15 hover:border-[var(--mj-gold)]/65",
    neutral:
      "border-[var(--mj-border-bright)] bg-[var(--mj-surface-raised)]/40 text-[var(--mj-text-muted)] hover:text-[var(--mj-text)] hover:border-[var(--mj-text-dim)]/60 hover:bg-[var(--mj-surface-hover)]/60",
    danger: "border-[var(--mj-red)]/30 bg-[var(--mj-red)]/5 text-[var(--mj-red)] hover:bg-[var(--mj-red)]/15 hover:border-[var(--mj-red)]/55",
  };
  const sizes = { sm: "px-2.5 py-1 text-xs [@media(pointer:coarse)]:min-h-9", md: "px-3 py-1.5 text-sm [@media(pointer:coarse)]:min-h-10" };
  return (
    <button
      type={type}
      autoFocus={autoFocus}
      title={title}
      onClick={onClick}
      disabled={disabled}
      className={`inline-flex items-center gap-1.5 rounded-lg border font-medium transition-all duration-150 active:scale-[0.98] disabled:opacity-40 disabled:cursor-default disabled:active:scale-100 cursor-pointer motion-reduce:transition-none motion-reduce:active:scale-100 ${tones[tone]} ${sizes[size]}`}
    >
      {children}
    </button>
  );
}
