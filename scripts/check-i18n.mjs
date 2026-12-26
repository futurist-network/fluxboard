// Проверка словаря: каждый ключ из t("…") / tk("…") в src/ должен быть в src/i18n.en.ts.
// Запуск: node scripts/check-i18n.mjs  (добавьте --list, чтобы вывести ключи по файлам).
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const root = new URL("../src/", import.meta.url).pathname;
const files = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path);
    else if (/\.tsx?$/.test(name) && !name.startsWith("i18n")) files.push(path);
  }
};
walk(root);

const call = /(?<![\w.])(?:t|tk|translate)\(\s*"((?:[^"\\]|\\.)*)"/g;
const used = new Map();
for (const file of files) {
  for (const match of readFileSync(file, "utf8").matchAll(call)) {
    const key = JSON.parse(`"${match[1]}"`);
    if (!used.has(key)) used.set(key, relative(root, file));
  }
}

const dictionary = readFileSync(join(root, "i18n.en.ts"), "utf8");
const entry = /^\s*"((?:[^"\\]|\\.)*)":\s*\n?\s*"((?:[^"\\]|\\.)*)",?\s*$/gm;
const known = new Map();
const repeated = [];
for (const match of dictionary.matchAll(entry)) {
  const key = JSON.parse(`"${match[1]}"`);
  if (known.has(key)) repeated.push(key);
  known.set(key, JSON.parse(`"${match[2]}"`));
}

if (process.argv.includes("--list")) {
  for (const [key, file] of used) console.log(`${file}\t${key}`);
}

const missing = [...used].filter(([key]) => !known.has(key));
const unused = [...known.keys()].filter((key) => !used.has(key));
const cyrillic = [...known].filter(([, value]) => /[А-Яа-яЁё]/.test(value));
const placeholders = (text) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(",");
const mismatched = [...known].filter(([key, value]) => placeholders(key) !== placeholders(value));

console.log(`ключей в коде: ${used.size}, в словаре: ${known.size}`);
const report = (title, list) => {
  if (list.length === 0) return;
  console.log(`\n${title}: ${list.length}`);
  for (const item of list) console.log(`  ${Array.isArray(item) ? `${item[0]}  ←  ${item[1]}` : item}`);
};
report("нет перевода", missing);
report("лишние ключи словаря (в коде не найдены)", unused);
report("повторяющиеся ключи", repeated);
report("кириллица в переводе", cyrillic);
report("подстановки не совпадают", mismatched);
process.exit(missing.length || repeated.length || cyrillic.length || mismatched.length ? 1 : 0);
