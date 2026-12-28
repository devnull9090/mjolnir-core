/**
 * Generic per-mod settings panel.
 *
 * Driven entirely by the mod's `mod.json` `"settings"` schema via the
 * `get_mod_settings` / `save_mod_settings` / `reset_mod_settings` Tauri
 * commands. Any code mod that declares settings gets a native configuration UI
 * with zero custom React code.
 */
import { rich, t } from "../../i18n";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ActionButton, ErrorNote, Spinner } from "@mjolnir/hub-kit";
import { settingLabels } from "./labels";
import { SettingControl } from "./SettingControl";
import {
  isFieldVisible,
  valuesDiffer,
  type ModSettingsPayload,
  type SettingField,
  type SettingValue,
} from "./types";

function groupBySection(fields: SettingField[]): Array<{ section: string | null; fields: SettingField[] }> {
  const groups: Array<{ section: string | null; fields: SettingField[] }> = [];
  for (const field of fields) {
    const sec = field.section ?? null;
    const last = groups[groups.length - 1];
    if (last && last.section === sec) {
      last.fields.push(field);
    } else {
      groups.push({ section: sec, fields: [field] });
    }
  }
  return groups;
}

export function ModSettingsPanel({ modId }: { modId: string }) {
  const [payload, setPayload] = useState<ModSettingsPayload | null>(null);
  const [draft, setDraft] = useState<Record<string, SettingValue>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const data = await invoke<ModSettingsPayload>("get_mod_settings", { modId });
      setPayload(data);
      setDraft(data.values);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, [modId]);

  useEffect(() => {
    void load();
  }, [load]);

  const handleSave = async () => {
    if (!payload || saving) return;
    setSaving(true);
    setSavedNotice(false);
    setError(null);
    try {
      const updated = await invoke<ModSettingsPayload>("save_mod_settings", {
        modId,
        values: draft,
      });
      setPayload(updated);
      setDraft(updated.values);
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2500);
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleResetAll = async () => {
    if (!payload || saving) return;
    setSaving(true);
    setSavedNotice(false);
    setError(null);
    try {
      const reset = await invoke<ModSettingsPayload>("reset_mod_settings", { modId });
      setPayload(reset);
      setDraft(reset.values);
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2500);
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  if (loading) {
    return (
      <div className="flex items-center gap-2 py-4 px-1 text-xs text-text-secondary">
        <Spinner className="w-4 h-4" />
        {t("mods.settings.loading", "Loading settings…")}
      </div>
    );
  }

  if (!payload || payload.schema.length === 0) {
    return error ? <ErrorNote>{t("mods.settings.load_error", "Could not load settings for {modId}: {error}", { modId, error })}</ErrorNote> : null;
  }

  const visibleFields = payload.schema.filter((f) => isFieldVisible(f, draft));
  // Keep the original schema, keys and values intact for validation and saving.
  const groups = groupBySection(visibleFields.map((field) => settingLabels(modId, field)));
  const dirty = valuesDiffer(draft, payload.values, payload.schema);
  const differsFromDefaults = valuesDiffer(draft, payload.defaults, payload.schema);

  return (
    <div className="mt-3 pt-3 border-t border-border-subtle/70 space-y-3">
      {error && <ErrorNote>{error}</ErrorNote>}

      <div className="space-y-4">
        {groups.map((group) => (
          <div key={group.fields[0].key}>
            {group.section && (
              <h5 className="text-[11px] font-semibold uppercase tracking-wider text-text-secondary mb-1">
                {group.section}
              </h5>
            )}
            <div className="divide-y divide-border-subtle/50">
              {group.fields.map((field) => (
                <SettingControl
                  key={field.key}
                  field={field}
                  value={draft[field.key] ?? payload.defaults[field.key]}
                  defaultValue={payload.defaults[field.key]}
                  disabled={saving}
                  onChange={(next) =>
                    setDraft((prev) => ({
                      ...prev,
                      [field.key]: next,
                    }))
                  }
                />
              ))}
            </div>
          </div>
        ))}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-border-subtle/50">
        <p className="text-[11px] text-text-secondary truncate" title={payload.file_path}>
          {rich("mods.settings.path", "Saved to {file}", {
            file: <code className="px-1 py-0.5 rounded bg-surface-primary">ue4ss/mjolnir-settings/{modId}.json</code>,
          })}
        </p>

        <div className="flex items-center gap-2">
          {savedNotice && (
            <span className="text-xs text-accent-green font-medium">{t("mods.settings.saved", "Saved")}</span>
          )}
          <ActionButton
            size="sm"
            tone="neutral"
            disabled={saving || !differsFromDefaults}
            onClick={() => void handleResetAll()}
          >
            {t("mods.settings.defaults", "Reset defaults")}
          </ActionButton>
          <ActionButton
            size="sm"
            disabled={saving || !dirty}
            onClick={() => void handleSave()}
          >
            {saving ? t("mods.settings.saving", "Saving…") : t("mods.settings.save", "Save settings")}
          </ActionButton>
        </div>
      </div>
    </div>
  );
}
