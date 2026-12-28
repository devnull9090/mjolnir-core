import { t } from "../i18n";
import { useId, useLayoutEffect, useRef, type ReactNode } from "react";
import { X } from "lucide-react";

/** A native modal keeps keyboard focus inside, restores it on close and
 * escapes the view's animation stacking context. */
export default function Dialog({
  title, onClose, children, busy = false,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  busy?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const label = useId();

  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-initial-focus]")?.focus();
    return () => dialog.close();
  }, []);

  return (
    <dialog
      ref={ref}
      className="launcher-dialog"
      aria-labelledby={label}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onClose();
      }}
      onClick={(event) => {
        if (!busy && event.target === event.currentTarget) onClose();
      }}
    >
      <div>
        <div className="flex items-center justify-between gap-4 border-b border-border-subtle px-5 py-3">
          <h2 id={label} className="text-base font-semibold">{title}</h2>
          <button type="button" className="icon-button" onClick={onClose} disabled={busy} aria-label={t("shell.close", "Close")}>
            <X size={18} />
          </button>
        </div>
        <div className="p-5">{children}</div>
      </div>
    </dialog>
  );
}
