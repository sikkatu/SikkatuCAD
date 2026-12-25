#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu

"""Скачивает примеры из MANIFEST.json в текущую папку и проверяет sha256.
Запуск:  python3 fetch_samples.py [папка_назначения]
Файл ref_ifc/AC20-FZK-Haus.ifc лежит внутри архива крейта ifc_rs, папка ids_cases внутри архива репозитория; скрипт
достаёт их оттуда."""
import hashlib, http.client, io, json, os, sys, tarfile, time, urllib.error, urllib.request
dest = sys.argv[1] if len(sys.argv) > 1 else '.'
here = os.path.dirname(os.path.abspath(__file__))


def fetch(url):
    """The bytes of `url`. A server that is busy (429, 5xx) or a line that breaks is asked again, five times in all."""
    for pause in (5, 15, 30, 60, None):
        try:
            with urllib.request.urlopen(url, timeout=120) as r:
                return r.read()
        except (urllib.error.URLError, OSError, http.client.HTTPException) as e:
            code = getattr(e, 'code', None)
            if pause is None or (code is not None and code != 429 and code < 500):
                raise
            print(f'again in {pause} s: {url}: {e}', flush=True)
            time.sleep(pause)


def digest(files):
    """Сумма папки: имена и содержимое по порядку имён. Сумма самого архива не годится: GitHub собирает его заново."""
    h = hashlib.sha256()
    for name in sorted(files):
        h.update(name.encode() + b'\0' + hashlib.sha256(files[name]).digest())
    return h.hexdigest()


def folder(e, target):
    """Папка `folder` из архива репозитория `url`: файлы с расширениями `kinds`."""
    have = {}
    for root, _, names in os.walk(target):
        for n in names:
            path = os.path.join(root, n)
            with open(path, 'rb') as f:
                have[os.path.relpath(path, target).replace(os.sep, '/')] = f.read()
    if have and digest({n: b for n, b in have.items() if n.endswith(tuple(e['kinds']))}) == e['sha256']:
        print('ok  ', e['path']); return
    files = {}
    with tarfile.open(fileobj=io.BytesIO(fetch(e['url'])), mode='r:gz') as tf:
        for m in tf:
            name = m.name.partition('/')[2]
            if m.isfile() and name.startswith(e['folder'] + '/') and name.endswith(tuple(e['kinds'])):
                files[name[len(e['folder']) + 1:]] = tf.extractfile(m).read()
    if digest(files) != e['sha256'] or any('..' in n.split('/') for n in files):
        sys.exit('SHA256 MISMATCH ' + e['path'])
    for name, data in files.items():
        path = os.path.join(target, *name.split('/'))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, 'wb') as f:
            f.write(data)
    print('got ', e['path'], len(files))


for e in json.load(open(os.path.join(here, 'MANIFEST.json'), encoding='utf-8')):
    target = os.path.join(dest, e['path'])
    if 'folder' in e:
        folder(e, target); continue
    if os.path.exists(target) and hashlib.sha256(open(target, 'rb').read()).hexdigest() == e['sha256']:
        print('ok  ', e['path']); continue
    os.makedirs(os.path.dirname(target), exist_ok=True)
    url = e['url']
    if '#' in url:
        crate, member = url.split('#')
        tf = tarfile.open(fileobj=io.BytesIO(fetch(crate)), mode='r:gz')
        data = next(tf.extractfile(m).read() for m in tf.getmembers() if m.name.endswith(member))
    else:
        data = fetch(url)
    if hashlib.sha256(data).hexdigest() != e['sha256']:
        sys.exit('SHA256 MISMATCH ' + e['path'])
    open(target, 'wb').write(data)
    print('got ', e['path'], len(data))
