import assert from "node:assert/strict";
import { test } from "node:test";
import type { EntryView } from "./api";
import { search } from "./fuzzy.ts";

let n = 0;
function entry(title: string, extra: { login?: string; url?: string; tags?: string[]; favorite?: boolean } = {}): EntryView {
  const fields = (["login", "url"] as const)
    .filter((f) => extra[f])
    .map((field) => ({ field, label: null, secret: false, value: extra[field]! }));
  return {
    id: String(n++), kind: "password", title, favorite: extra.favorite ?? false, tags: extra.tags ?? [],
    created_at: 0, updated_at: 0,
    fields: [...fields, { field: "password", label: null, secret: true, value: null }],
  };
}

const all = [
  entry("GitHub", { login: "octocat@example.com", url: "https://github.com", tags: ["код"] }),
  entry("GitLab", { url: "https://gitlab.example.com" }),
  entry("Почта", { login: "anna@example.com", tags: ["личное"] }),
  entry("Інтернет-банк", { url: "https://www.bank.example" }),
  entry("Счёт за свет"),
  entry("Рабочий сервер", { tags: ["production"] }),
];
const titles = (q: string, list = all) => search(list, q).map((e) => e.title);

test("название, логин, адрес и теги", () => {
  assert.equal(titles("github")[0], "GitHub");
  assert.deepEqual(titles("octocat"), ["GitHub"]);
  assert.deepEqual(titles("bank.ex"), ["Інтернет-банк"]);
  assert.deepEqual(titles("личное"), ["Почта"]);
});

test("неверная раскладка", () => {
  assert.deepEqual(titles("пше").slice(0, 2), ["GitHub", "GitLab"]);
  assert.equal(titles("gjxnf")[0], "Почта");
  assert.equal(titles("synthytn")[0], "Інтернет-банк");
});

test("опечатки", () => {
  assert.equal(titles("githib")[0], "GitHub");
  assert.equal(titles("gihtub")[0], "GitHub");
  assert.equal(titles("почьа")[0], "Почта");
  assert.equal(titles("prodaction")[0], "Рабочий сервер");
});

test("сокращение и буква ё", () => {
  assert.equal(titles("gthb")[0], "GitHub");
  assert.equal(titles("счет")[0], "Счёт за свет");
});

test("все слова обязательны", () => {
  assert.deepEqual(titles("github octocat"), ["GitHub"]);
  assert.deepEqual(titles("github личное"), []);
  assert.deepEqual(titles("zzzz"), []);
});

test("точное совпадение выше похожего, избранное выше равных", () => {
  const list = [entry("Mainframe"), entry("Mail"), entry("Старый Mail"), entry("Старый Mail 2", { favorite: true })];
  assert.deepEqual(titles("mail", list), ["Mail", "Старый Mail 2", "Старый Mail", "Mainframe"]);
  assert.equal(titles("", list)[0], "Старый Mail 2");
});

test("5000 записей быстрее 50 мс", () => {
  const list = Array.from({ length: 5000 }, (_, i) =>
    entry(`Запись ${i}`, { login: `user${i}@example.com`, url: `https://site${i}.example.com/login`, tags: ["work", `t${i % 40}`] }));
  search(list, "разогрев");
  for (const q of ["з", "запись 49", "user4999", "упячка", "сайтик работа", "examlpe"]) {
    const start = performance.now();
    search(list, q);
    const ms = performance.now() - start;
    console.log(`${q}: ${ms.toFixed(1)} мс`);
    assert.ok(ms < 50, `${q}: ${ms.toFixed(1)} мс`);
  }
});
