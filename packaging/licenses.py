"""Gathers the licenses of every library in Tide.exe: python3 licenses.py TREE METADATA EDITOR_LICENSES OUT"""
import glob, json, os, sys

tree, meta, editor, out = sys.argv[1:]
known = {(p['name'], p['version']): p for p in json.load(open(meta))['packages']}
texts, without = {}, []
for line in open(tree):
    part = line.split()
    if len(part) < 2 or part[0] in ('tide', 'libxdo', 'native-tls'):  # Tide's own
        continue
    p = known[(part[0], part[1].lstrip('v'))]
    name = f"{p['name']} {p['version']} ({p['license']})"
    starts = ('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'UNLICENSE', 'COPYRIGHT')
    files = sorted(f for f in glob.glob(os.path.dirname(p['manifest_path']) + '/*') if os.path.isfile(f) and os.path.basename(f).upper().startswith(starts))
    if not files:
        without.append(name)
    for f in files:
        texts.setdefault(open(f, errors='replace').read().strip().replace('\r\n', '\n'), set()).add(name)
rule = '\n' + '=' * 70 + '\n'
with open(out, 'w') as o:
    o.write('Tide is built with these libraries. Each is followed by its license.\n')
    for text, names in sorted(texts.items(), key=lambda t: (-len(t[1]), t[0])):
        o.write(rule + '\n'.join(sorted(names)) + '\n' + '-' * 70 + '\n\n' + text + '\n')
    o.write(rule + 'These name their license but carry no copy of it:\n' + '\n'.join(sorted(set(without))) + '\n')
    for title, file in (('The text editor', editor), ('Microsoft Edge WebView2 (WebView2Loader.dll)', os.path.join(os.path.dirname(__file__), 'webview2-license.txt'))):
        o.write(rule + title + '\n' + '-' * 70 + '\n\n' + open(file).read())
