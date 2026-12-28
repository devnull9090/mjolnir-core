import { getLocale, plural, t } from "../i18n";
import { useState } from "react";
import { formatSize, type EacStatus } from "../launch/preflight";

/** The file inventory can contain thousands of rows. Only render it when expanded. */
export default function AffectedFiles({ status }: { status: EacStatus }) {
  const [expanded, setExpanded] = useState(false);
  const count = status.active_mod_paks.length;
  const tools = status.active_ue4ss_files.length;
  return (
    <div className="space-y-2 rounded-lg border border-border-subtle bg-surface-primary p-3 text-[13px] text-text-secondary">
      <p className="text-text-primary">
        {t("launch.affected", "{files} and {tools} · {size}", {
          files: plural("launch.mod_files", count, "{total} mod file", "{total} mod files", {
            total: count.toLocaleString(getLocale()),
          }),
          tools: plural("launch.tools", tools, "{count} UE4SS or DLL item", "{count} UE4SS or DLL items"),
          size: formatSize(status.active_bytes),
        })}
      </p>
      <p>{t("launch.aside_note", "Set Aside moves these files out of the game folder. You can restore them from Home’s play options.")}</p>
      <details onToggle={(event) => setExpanded(event.currentTarget.open)}>
        <summary className="cursor-pointer text-mjolnir-gold">{t("launch.review_files", "Review affected files")}</summary>
        {expanded && (
          <ul className="mt-2 max-h-36 select-text overflow-auto font-mono text-[11px] break-all">
            {status.active_mod_paks.concat(status.active_ue4ss_files).map((file) => <li key={file}>{file}</li>)}
          </ul>
        )}
      </details>
    </div>
  );
}
