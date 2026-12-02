/**
 * Shared types and pure helpers for the generic per-mod settings API.
 * Mirrors apps/launcher/src-tauri/src/mod_settings.rs.
 */

export type SettingType = "color" | "select" | "boolean" | "number" | "string";

export type SettingValue = string | number | boolean;

export interface SettingOption {
  value: string;
  label: string;
}

export interface VisibleWhen {
  key: string;
  equals: SettingValue;
}

export interface SettingField {
  key: string;
  type: SettingType;
  label: string;
  description?: string;
  section?: string;
  default: SettingValue;
  options?: SettingOption[];
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  placeholder?: string;
  max_length?: number;
  visible_when?: VisibleWhen;
}

export interface ModSettingsPayload {
  mod_id: string;
  schema: SettingField[];
  values: Record<string, SettingValue>;
  defaults: Record<string, SettingValue>;
  file_path: string;
}

export function isFieldVisible(
  field: SettingField,
  values: Record<string, SettingValue>,
): boolean {
  if (!field.visible_when) return true;
  return values[field.visible_when.key] === field.visible_when.equals;
}

export function normalizeHexDraft(raw: string): string | null {
  const hex = raw.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]+$/.test(hex)) return null;
  if (hex.length === 6) return `#${hex.toUpperCase()}`;
  if (hex.length === 3) {
    return `#${hex
      .split("")
      .map((c) => `${c}${c}`)
      .join("")
      .toUpperCase()}`;
  }
  return null;
}

export function valuesDiffer(
  a: Record<string, SettingValue>,
  b: Record<string, SettingValue>,
  schema: SettingField[],
): boolean {
  return schema.some((field) => a[field.key] !== b[field.key]);
}
