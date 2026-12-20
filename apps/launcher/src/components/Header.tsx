import { useRef } from "react";
import { Bell, Search, X } from "lucide-react";
import AccountChip from "./AccountChip";
import CrashBanner from "./CrashBanner";
import SignInBanner from "./SignInBanner";
import UpdaterBanner, { type UpdateState } from "./UpdaterBanner";
import type { HubPulse } from "../hub/useHubPulse";

export default function Header({
  pulse, updater, onOpenUpdates, onSearch,
}: {
  pulse: HubPulse;
  updater: UpdateState;
  onOpenUpdates: () => void;
  onSearch: () => void;
}) {
  const notices = useRef<HTMLDivElement>(null);
  return (
    <header className="top-bar">
      <button onClick={onSearch} className="search-trigger" aria-keyshortcuts="Control+k" aria-haspopup="dialog">
        <Search size={16} aria-hidden />
        <span className="truncate">Search mods, maps and more</span>
        <kbd>Ctrl K</kbd>
      </button>

      <div className="ml-auto flex shrink-0 items-center gap-3">
        <span className="hub-status">
          <span className={pulse.loading || pulse.error ? "status-dot" : "status-dot online"} />
          {pulse.loading ? "Connecting…" : pulse.error ? "Hub offline" : "Hub online"}
        </span>
        <div className="notification-center">
          <button type="button" popoverTarget="notices" className="icon-button" aria-label="Notifications" title="Notifications">
            <Bell size={18} aria-hidden />
          </button>
          <div id="notices" popover="auto" ref={notices} aria-label="Notifications">
            <div className="flex items-center justify-between px-4 py-2">
              <h2 className="font-semibold text-sm">Notifications</h2>
              <button className="icon-button" popoverTarget="notices" popoverTargetAction="hide" aria-label="Close notifications">
                <X size={16} />
              </button>
            </div>
            {/* Keep all three subscriptions alive while the popover is closed. */}
            <div className="notices-list">
              <CrashBanner onPair={() => notices.current?.hidePopover()} />
              <UpdaterBanner updater={updater} onOpenUpdates={() => {
                notices.current?.hidePopover();
                onOpenUpdates();
              }} />
              <SignInBanner onPair={() => notices.current?.hidePopover()} />
            </div>
            <p className="notices-empty">You're all caught up.</p>
          </div>
        </div>
        <div className="h-5 border-l border-border-subtle" />
        <AccountChip />
      </div>
    </header>
  );
}
