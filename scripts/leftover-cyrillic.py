#!/usr/bin/env python3
"""Кириллица в src/ вне комментариев и вне t("…")/tk("…"): то, что осталось без перевода."""
import glob, re, sys

cyr = re.compile(r"[А-Яа-яЁё]")
found = 0
for path in sorted(glob.glob("src/**/*.ts*", recursive=True)):
    if "/i18n" in path:
        continue
    text = open(path, encoding="utf-8").read()
    # Вырезаем блочные комментарии, сохраняя номера строк.
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    for number, line in enumerate(text.split("\n"), 1):
        line = re.sub(r'(?<![\w.])(?:t|tk|translate)\(\s*"(?:[^"\\]|\\.)*"', "", line)
        line = re.sub(r"(^|\s)//.*$", "", line)
        if cyr.search(line):
            found += 1
            print(f"{path}:{number}: {line.strip()}")
print(f"осталось строк: {found}")
sys.exit(1 if found else 0)
