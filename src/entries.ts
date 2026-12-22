import type { EntryView, FieldRef, FieldView, Kind } from "./api";

export const KIND_LABEL: Record<Kind, string> = { password: "Пароль", token: "Токен", link: "Ссылка" };

const FIELD_LABEL: Record<string, string> = {
  url: "Адрес",
  login: "Логин",
  password: "Пароль",
  service: "Сервис",
  token: "Токен",
  expires_at: "Срок действия",
  note: "Заметка",
  description: "Описание",
};

export const fieldKey = (f: FieldRef) => (typeof f === "string" ? f : `custom-${f.custom}`);
export const fieldLabel = (f: FieldView) => f.label ?? FIELD_LABEL[fieldKey(f.field)];

const find = (e: EntryView, ...names: string[]) =>
  names.map((n) => e.fields.find((f) => f.field === n)).find(Boolean);

/** Что копирует кнопка в строке списка. */
export const primaryField = (e: EntryView) =>
  find(e, "password", "token", "url", "login") ?? e.fields[0];

export const subtitle = (e: EntryView) => find(e, "login", "service", "url")?.value ?? KIND_LABEL[e.kind];

export type Filter =
  | { by: "all" }
  | { by: "favorite" }
  | { by: "kind"; kind: Kind }
  | { by: "tag"; tag: string };

export function matches(e: EntryView, filter: Filter): boolean {
  switch (filter.by) {
    case "all": return true;
    case "favorite": return e.favorite;
    case "kind": return e.kind === filter.kind;
    case "tag": return e.tags.some((t) => sameTag(t, filter.tag));
  }
}

export const sameTag = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** Каждое слово запроса должно найтись в названии, логине, адресе, сервисе или тегах. */
export function search(entries: EntryView[], query: string): EntryView[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return entries;
  return entries.filter((e) => {
    const text = [e.title, ...e.tags, ...["login", "url", "service"].map((n) => find(e, n)?.value ?? "")]
      .join("\n")
      .toLowerCase();
    return words.every((w) => text.includes(w));
  });
}

const collator = new Intl.Collator("ru", { numeric: true, sensitivity: "base" });

export const sortEntries = (list: EntryView[]) =>
  [...list].sort((a, b) => Number(b.favorite) - Number(a.favorite) || collator.compare(a.title, b.title));

export function collectTags(entries: EntryView[]): { tag: string; count: number }[] {
  const tags = new Map<string, { tag: string; count: number }>();
  for (const tag of entries.flatMap((e) => e.tags)) {
    const seen = tags.get(tag.toLowerCase());
    if (seen) seen.count += 1;
    else tags.set(tag.toLowerCase(), { tag, count: 1 });
  }
  return [...tags.values()].sort((a, b) => collator.compare(a.tag, b.tag));
}

const days = new Intl.PluralRules("ru");
const DAY_WORD: Record<string, string> = { one: "день", few: "дня", many: "дней", other: "дня" };

export function expiry(date: string): { text: string; urgent: boolean } {
  const [y, m, d] = date.split("-").map(Number);
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const left = Math.round((new Date(y, m - 1, d).getTime() - today.getTime()) / 86_400_000);
  if (Number.isNaN(left)) return { text: "", urgent: false };
  if (left < 0) return { text: "истёк", urgent: true };
  if (left === 0) return { text: "истекает сегодня", urgent: true };
  return { text: `ещё ${left} ${DAY_WORD[days.select(left)]}`, urgent: left <= 14 };
}

export const formatDate = (date: string | number) =>
  new Date(typeof date === "string" ? `${date}T00:00` : date).toLocaleDateString("ru", {
    day: "numeric", month: "long", year: "numeric",
  });
