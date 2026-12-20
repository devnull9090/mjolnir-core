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
        {count.toLocaleString()} mod file{count === 1 ? "" : "s"} and {tools} UE4SS or DLL item{tools === 1 ? "" : "s"} · {formatSize(status.active_bytes)}
      </p>
      <p>Set Aside moves these files out of the game folder. You can restore them from Home’s play options.</p>
      <details onToggle={(event) => setExpanded(event.currentTarget.open)}>
        <summary className="cursor-pointer text-mjolnir-gold">Review affected files</summary>
        {expanded && (
          <ul className="mt-2 max-h-36 select-text overflow-auto font-mono text-[11px] break-all">
            {status.active_mod_paks.concat(status.active_ue4ss_files).map((file) => <li key={file}>{file}</li>)}
          </ul>
        )}
      </details>
    </div>
  );
}
