/**
 * DRY field renderer for the generic mod settings schema.
 *
 * One component maps every declared `SettingField` (`color`, `select`,
 * `boolean`, `number`, `string`) to a consistent launcher-styled control,
 * with a per-field reset action whenever the value differs from default.
 */
import { t } from "../../i18n";
import { useEffect, useId, useState } from "react";
import { Select } from "@mjolnir/hub-kit";
import { normalizeHexDraft, type SettingField, type SettingValue } from "./types";

function ColorInput({
  id,
  value,
  label,
  disabled,
  onChange,
}: {
  id: string;
  value: string;
  label: string;
  disabled?: boolean;
  onChange: (next: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => {
    setDraft(value);
  }, [value]);

  const pickerValue = normalizeHexDraft(value) ?? "#FFFFFF";
  const validDraft = normalizeHexDraft(draft);

  return (
    <div className="flex items-center gap-2">
      <label
        className="relative w-9 h-9 rounded-lg border border-border-subtle overflow-hidden cursor-pointer shrink-0 shadow-inner"
        style={{ backgroundColor: pickerValue }}
        title={t("mods.settings.pick", "Pick {label}", { label })}
      >
        <input
          type="color"
          aria-label={t("mods.settings.picker", "{label} color picker", { label })}
          value={pickerValue}
          disabled={disabled}
          onChange={(e) => {
            const next = e.target.value.toUpperCase();
            setDraft(next);
            onChange(next);
          }}
          className="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
        />
      </label>
      <input
        id={id}
        type="text"
        value={draft}
        disabled={disabled}
        maxLength={7}
        spellCheck={false}
        placeholder="#RRGGBB"
        aria-label={t("mods.settings.hex", "{label} hex value", { label })}
        onChange={(e) => {
          const text = e.target.value;
          setDraft(text);
          const norm = normalizeHexDraft(text);
          if (norm) onChange(norm);
        }}
        onBlur={() => {
          const norm = normalizeHexDraft(draft);
          setDraft(norm ?? value);
        }}
        className={`w-28 px-2.5 py-1.5 rounded-lg bg-surface-primary border text-xs font-mono uppercase text-text-primary transition-colors
          ${validDraft ? "border-border-subtle focus:border-mjolnir-gold/60" : "border-accent-red/60"}`}
      />
    </div>
  );
}

function NumberInput({
  id,
  field,
  value,
  disabled,
  onChange,
}: {
  id: string;
  field: SettingField;
  value: number;
  disabled?: boolean;
  onChange: (next: number) => void;
}) {
  const hasRange = typeof field.min === "number" && typeof field.max === "number";
  const step = field.step ?? (hasRange && field.max! - field.min! <= 2 ? 0.05 : 1);

  const commit = (raw: string) => {
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return;
    let clamped = parsed;
    if (typeof field.min === "number") clamped = Math.max(field.min, clamped);
    if (typeof field.max === "number") clamped = Math.min(field.max, clamped);
    onChange(clamped);
  };

  return (
    <div className="flex items-center gap-3 min-w-[200px]">
      {hasRange && (
        <input
          type="range"
          min={field.min}
          max={field.max}
          step={step}
          value={value}
          disabled={disabled}
          aria-label={field.label}
          onChange={(e) => commit(e.target.value)}
          className="flex-1 accent-mjolnir-gold cursor-pointer"
        />
      )}
      <div className="flex items-center gap-1">
        <input
          id={id}
          type="number"
          min={field.min}
          max={field.max}
          step={step}
          value={value}
          disabled={disabled}
          onChange={(e) => commit(e.target.value)}
          className="w-20 px-2.5 py-1.5 rounded-lg bg-surface-primary border border-border-subtle text-xs font-mono text-right text-text-primary focus:border-mjolnir-gold/60"
        />
        {field.unit && (
          <span className="text-xs text-text-secondary select-none">{field.unit}</span>
        )}
      </div>
    </div>
  );
}

export function SettingControl({
  field,
  value,
  defaultValue,
  disabled,
  onChange,
}: {
  field: SettingField;
  value: SettingValue;
  defaultValue: SettingValue;
  disabled?: boolean;
  onChange: (next: SettingValue) => void;
}) {
  const id = useId();
  const isModified = value !== defaultValue;

  const renderControl = () => {
    switch (field.type) {
      case "color":
        return (
          <ColorInput
            id={id}
            value={typeof value === "string" ? value : String(defaultValue)}
            label={field.label}
            disabled={disabled}
            onChange={onChange}
          />
        );
      case "select":
        return (
          <div className="flex justify-end">
            <Select
              id={id}
              size="sm"
              align="right"
              className="w-56"
              value={typeof value === "string" ? value : String(defaultValue)}
              options={field.options ?? []}
              disabled={disabled}
              ariaLabel={field.label}
              onChange={onChange}
            />
          </div>
        );
      case "boolean": {
        const checked = Boolean(value);
        return (
          <button
            id={id}
            type="button"
            role="switch"
            aria-checked={checked}
            aria-label={field.label}
            disabled={disabled}
            onClick={() => onChange(!checked)}
            className={`relative w-11 h-6 rounded-full transition-colors duration-200 cursor-pointer shrink-0 disabled:opacity-50
              ${checked ? "bg-accent-green" : "bg-surface-hover"}`}
          >
            <span
              className={`absolute top-0.5 left-0.5 w-5 h-5 bg-white rounded-full shadow-md transition-transform duration-200
                ${checked ? "translate-x-5" : "translate-x-0"}`}
            />
          </button>
        );
      }
      case "number":
        return (
          <NumberInput
            id={id}
            field={field}
            value={typeof value === "number" ? value : Number(defaultValue) || 0}
            disabled={disabled}
            onChange={onChange}
          />
        );
      case "string":
        return (
          <input
            id={id}
            type="text"
            value={typeof value === "string" ? value : String(defaultValue ?? "")}
            placeholder={field.placeholder}
            maxLength={field.max_length}
            disabled={disabled}
            onChange={(e) => onChange(e.target.value)}
            className="w-56 px-2.5 py-1.5 rounded-lg bg-surface-primary border border-border-subtle text-xs text-text-primary focus:border-mjolnir-gold/60"
          />
        );
    }
  };

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 py-2.5">
      <div className="min-w-0 flex-1 pr-2">
        <div className="flex items-center gap-2">
          <label htmlFor={id} className="text-sm font-medium text-text-primary cursor-pointer">
            {field.label}
          </label>
          {isModified && (
            <button
              type="button"
              disabled={disabled}
              onClick={() => onChange(defaultValue)}
              title={t("mods.settings.reset_field", "Reset {label} to default", { label: field.label })}
              className="text-[11px] text-mjolnir-gold hover:underline cursor-pointer disabled:opacity-50"
            >
              {t("mods.settings.reset", "reset")}
            </button>
          )}
        </div>
        {field.description && (
          <p className="text-xs text-text-secondary mt-0.5">{field.description}</p>
        )}
      </div>
      <div className="shrink-0">{renderControl()}</div>
    </div>
  );
}
