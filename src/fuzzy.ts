import type { EntryView } from "./api";
import { compareEntries, plainValue } from "./entries.ts";

// Одни и те же клавиши в латинской, русской и украинской раскладках.
const EN = "`qwertyuiop[]asdfghjkl;'zxcvbnm,.";
const RU = "ёйцукенгшщзхъфывапролджэячсмитьбю";
const UK = "'йцукенгшщзхїфівапролджєячсмитьбю";

const layout = (from: string, to: string) => new Map([...from].map((c, i) => [c, to[i]]));
const LAYOUTS = [new Map([...layout(UK, EN), ...layout(RU, EN)]), layout(EN, RU), layout(EN, UK)];

const fold = (s: string) => s.toLowerCase().replaceAll("ё", "е");

/** Запрос как набран и он же, набранный в другой раскладке: «пше» → «git». */
function variants(query: string): string[] {
  const q = query.toLowerCase();
  const all = [q, ...LAYOUTS.map((map) => [...q].map((c) => map.get(c) ?? c).join(""))];
  return [...new Set(all.map(fold))];
}

interface Field {
  text: string;
  tokens: string[];
  weight: number;
}

const cache = new WeakMap<EntryView, Field[]>();

function fieldsOf(entry: EntryView): Field[] {
  let fields = cache.get(entry);
  if (!fields) {
    const make = (value: string | null | undefined, weight: number): Field[] => {
      if (!value) return [];
      const text = fold(value);
      return [{ text, tokens: text.split(/[^\p{L}\p{N}]+/u).filter(Boolean), weight }];
    };
    fields = [
      ...make(entry.title, 1),
      ...entry.tags.flatMap((t) => make(t, 0.8)),
      ...make(plainValue(entry, "login"), 0.8),
      ...make(plainValue(entry, "service"), 0.8),
      ...make(plainValue(entry, "url")?.replace(/^https?:\/\/(www\.)?/i, ""), 0.7),
    ];
    cache.set(entry, fields);
  }
  return fields;
}

function strictScore({ text, tokens }: Field, word: string): number {
  if (text === word) return 100;
  if (text.startsWith(word)) return 90;
  if (tokens.some((t) => t.startsWith(word))) return 75;
  if (text.includes(word)) return 60;
  return word.length >= 3 && tokens.some((t) => isAbbreviation(t, word)) ? 35 : 0;
}

/** «gthb» → «github»: те же буквы по порядку, начиная с первой. */
function isAbbreviation(token: string, word: string): boolean {
  if (token[0] !== word[0] || token.length > word.length * 3) return false;
  let i = 0;
  for (const c of token) if (c === word[i]) i += 1;
  return i === word.length;
}

function typoScore({ tokens }: Field, word: string): number {
  const allowed = word.length >= 8 ? 2 : word.length >= 4 ? 1 : 0;
  if (!allowed) return 0;
  let best = Infinity;
  for (const t of tokens) best = Math.min(best, prefixDistance(t, word, allowed));
  return best <= allowed ? 30 - best * 8 : 0;
}

// Три последние строки таблицы расстояний. Общие для всех вызовов: на тысячах записей
// создание массивов заметно дольше самих сравнений.
let rows = [new Uint8Array(64), new Uint8Array(64), new Uint8Array(64)];

/**
 * Сколько правок отделяет слово от начала токена. Перестановка соседних букв считается за одну.
 * Считает только клетки не дальше `limit` от диагонали: остальные заведомо больше.
 */
function prefixDistance(token: string, word: string, limit: number): number {
  const n = word.length;
  if (token.length < n - limit) return Infinity;
  if (!sharesStart(token, word, limit)) return Infinity;
  const width = Math.min(token.length, n + limit);
  if (width + 2 > rows[0].length) rows = rows.map(() => new Uint8Array(width * 2));
  let [before, prev, row] = rows;
  const far = limit + 1;
  for (let j = 0; j <= width; j++) prev[j] = Math.min(j, far);
  for (let i = 1; i <= n; i++) {
    const from = Math.max(1, i - limit);
    const to = Math.min(width, i + limit);
    row[from - 1] = from === 1 ? Math.min(i, far) : far;
    let min = row[from - 1];
    for (let j = from; j <= to; j++) {
      const same = word[i - 1] === token[j - 1];
      let d = Math.min(prev[j - 1] + (same ? 0 : 1), row[j - 1] + 1, prev[j] + 1);
      if (i > 1 && j > 1 && word[i - 1] === token[j - 2] && word[i - 2] === token[j - 1]) {
        d = Math.min(d, before[j - 2] + 1);
      }
      row[j] = Math.min(d, far);
      min = Math.min(min, row[j]);
    }
    if (to < width) row[to + 1] = far;
    if (min > limit) return Infinity;
    [before, prev, row] = [prev, row, before];
  }
  let best = far;
  for (let j = Math.max(0, n - limit); j <= width; j++) best = Math.min(best, prev[j]);
  return best;
}

/**
 * Из первых `limit + 1` букв слова хотя бы одна обязана уцелеть и стоять почти на месте.
 * Быстрая проверка отсекает большинство токенов, в том числе все в другом алфавите.
 */
function sharesStart(token: string, word: string, limit: number): boolean {
  for (let i = 0; i <= limit; i++) {
    for (let j = 0; j <= 2 * limit; j++) if (word[i] === token[j]) return true;
  }
  return false;
}

type Scorer = (field: Field, word: string) => number;

/** Каждое слово запроса должно найтись хотя бы в одном поле. */
function scoreEntry(entry: EntryView, queries: string[][], scorer: Scorer): number {
  const fields = fieldsOf(entry);
  let best = 0;
  queries.forEach((words, v) => {
    let sum = 0;
    for (const word of words) {
      let top = 0;
      for (const f of fields) top = Math.max(top, scorer(f, word) * f.weight);
      if (!top) return;
      sum += top;
    }
    best = Math.max(best, (sum / words.length) * (v ? 0.95 : 1));
  });
  return best;
}

/** Ниже этого числа точных находок показываем и похожие. */
const ENOUGH = 5;

/** Записи по убыванию сходства; без запроса — в обычном порядке. */
export function search(entries: EntryView[], query: string): EntryView[] {
  const queries = variants(query)
    .map((q) => q.split(/\s+/).filter(Boolean))
    .filter((words) => words.length);
  if (!queries.length) return [...entries].sort(compareEntries);

  const collect = (list: EntryView[], scorer: Scorer) =>
    list
      .map((entry) => ({ entry, score: scoreEntry(entry, queries, scorer) }))
      .filter((r) => r.score > 0)
      .sort((a, b) => b.score - a.score || compareEntries(a.entry, b.entry))
      .map((r) => r.entry);

  const strict = collect(entries, strictScore);
  if (strict.length >= ENOUGH) return strict;
  const found = new Set(strict);
  const withTypos: Scorer = (f, w) => strictScore(f, w) || typoScore(f, w);
  return [...strict, ...collect(entries.filter((e) => !found.has(e)), withTypos)];
}
