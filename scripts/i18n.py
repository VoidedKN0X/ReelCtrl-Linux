#!/usr/bin/env python3
"""Translations for ReelCtrl (no Android original: every text is translated here).

  python3 -I scripts/i18n.py            build data/i18n/{nl,fr,de}.json from data/i18n/manual-*.json
                                        with the texts the code uses (t(), f(), p()), and list
                                        what's missing in data/i18n/missing.tsv
  python3 -I scripts/i18n.py --list     print every text the code uses (one JSON list)
"""
import json, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIT = r'"((?:[^"\\]|\\.)*)"'

def unesc(s):
    return json.loads('"' + s + '"')

def used():
    out = []
    for d, _, files in os.walk(os.path.join(ROOT, 'src')):
        for f in sorted(files):
            if not f.endswith('.rs'):
                continue
            s = open(os.path.join(d, f), encoding='utf-8').read()
            for m in re.finditer(r'(?<![A-Za-z0-9_.])(?:crate::i18n::)?[tf]\(\s*' + LIT, s):
                out.append(unesc(m.group(1)))
            for m in re.finditer(r'(?<![A-Za-z0-9_.])(?:crate::i18n::)?p\(\s*' + LIT + r'\s*,\s*' + LIT, s):
                out += [unesc(m.group(1)), unesc(m.group(2))]
            # Names given to t() through tables (CATEGORIES, TOPICS, filter labels…).
            for m in re.finditer(r'//\s*i18n:\s*(.*)', s):
                pass
    # Table texts translated with t(name) at run time.
    extra = os.path.join(ROOT, 'data', 'i18n', 'extra.json')
    if os.path.exists(extra):
        out += json.load(open(extra, encoding='utf-8'))
    seen, res = set(), []
    for x in out:
        if x not in seen:
            seen.add(x)
            res.append(x)
    return res

def main():
    keys = used()
    if '--list' in sys.argv:
        print(json.dumps(keys, ensure_ascii=False, indent=0))
        return
    missing = []
    for lang in ('nl', 'fr', 'de'):
        p = os.path.join(ROOT, 'data', 'i18n', f'manual-{lang}.json')
        manual = json.load(open(p, encoding='utf-8')) if os.path.exists(p) else {}
        table = {}
        for k in keys:
            v = manual.get(k)
            if v is None:
                missing.append((lang, k))
                continue
            # The same {placeholders} as the English text.
            if sorted(re.findall(r'\{[a-z0-9_]+\}', k)) != sorted(re.findall(r'\{[a-z0-9_]+\}', v)):
                missing.append((lang, k + '  (placeholders differ)'))
                continue
            table[k] = v
        json.dump(table, open(os.path.join(ROOT, 'data', 'i18n', f'{lang}.json'), 'w', encoding='utf-8'), ensure_ascii=False, indent=0, sort_keys=True)
    with open(os.path.join(ROOT, 'data', 'i18n', 'missing.tsv'), 'w', encoding='utf-8') as f:
        for lang, k in missing:
            f.write(f'{lang}\t{k}\n')
    print(f'{len(keys)} texts, {len(missing)} missing')

main()
