import type { LucideIcon } from "lucide-react";

export default function Sections<K extends string>({
  label, options, value, onSelect,
}: {
  label: string;
  options: { id: K; label: string; icon?: LucideIcon; count?: number }[];
  value: K;
  onSelect: (next: K) => void;
}) {
  return (
    <div role="group" aria-label={label} className="sections">
      {options.map(({ id, label, icon: Icon, count }) => (
        <button key={id} type="button" aria-pressed={id === value} onClick={() => onSelect(id)}>
          {Icon && <Icon size={16} aria-hidden />}
          {label}
          {count !== undefined && <span>{count}</span>}
        </button>
      ))}
    </div>
  );
}
