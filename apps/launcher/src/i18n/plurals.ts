export type PluralForms = { one: string; other: string } & Partial<Record<Intl.LDMLPluralRule, string>>;

const rules = new Map<string, Intl.PluralRules>();

// English defaults follow English grammar even if there is no localized
// version of this message. A pack can supply additional CLDR categories
// without requiring any changes at the call site.
export function selectPlural(
  language: string, count: number, translated: string | PluralForms | undefined, one: string, other: string,
): string {
  const fallback = count === 1 ? one : other;
  if (!translated || typeof translated !== "object") return fallback;

  let rule = rules.get(language);
  if (!rule) {
    rule = new Intl.PluralRules(language);
    rules.set(language, rule);
  }
  const category = rule.select(count);
  return translated[category] || translated.other || fallback;
}
