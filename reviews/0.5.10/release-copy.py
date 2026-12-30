"""D9-D10-01. Compare the release-note heredoc with both local manifest snapshots."""
import argparse
from pathlib import Path
import re
import subprocess
import xml.etree.ElementTree as ET

repo = Path(__file__).resolve().parents[1] / 'app'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--previous', default='HEAD', help='local tree for prior release')
parser.add_argument('--target', default=None, help='target tree, defaults to working copy (empty string for staged index)')
parser.add_argument('--reproduce', action='store_true', help='test prior copy against target manifest')
args = parser.parse_args()


def show(rev, path):
    if rev is None:
        return (repo / path).read_text()
    return subprocess.check_output(['git', '-C', repo, 'show', f'{rev}:{path}'], text=True)


def manifest(rev):
    attrs = ET.fromstring(show(rev, 'AndroidManifest.xml')).attrib
    android = '{http://schemas.android.com/apk/res/android}'
    return attrs['package'], attrs[android+'versionName'], int(attrs[android+'versionCode'])


def split_notes(rev):
    workflow = show(rev, '.github/workflows/release.yml')
    prefix, opening, rest = workflow.partition("cat > notes.md <<'MD'\n")
    body, end, suffix = rest.partition('\n          MD\n')
    if not opening or not end:
        raise SystemExit('Missing release notes block')
    return prefix, body, suffix


prev_pkg, prev_ver, prev_code = manifest(args.previous)
pkg, ver, code = manifest(args.target)
if pkg != prev_pkg or code <= prev_code or tuple(map(int, ver.split('.'))) <= tuple(map(int, prev_ver.split('.'))):
    raise SystemExit('Expected an in-place upgrade with increased version name and code')
old = split_notes(args.previous)
new = split_notes(args.target)
if old[::2] != new[::2]:
    raise SystemExit('Workflow changed outside release notes')
notes = (old if args.reproduce else new)[1]
headings = re.findall(r'(?:Romgi3Ds |New in )(\d+\.\d+\.\d+).*?Android version code (\d+)', notes)
if headings != [(ver, str(code))]:
    raise SystemExit(f'D9-D10-01 FAIL: notes {headings}, expected {ver} code {code}')
for phrase in [f'Updating from 0.5.8 or {prev_ver}?', 'in place', 'controller focus',
               'left stick (**L3**) for **One screen**', 'right stick (**R3**) for **Reconnect**',
               'even from one screen', 'TorBox download or an app update', 'confirm separately',
               'Settings → Lower screen startup → Activity first', '**Auto** remains the default',
               'fully close', '0.4.1 or Romgi3Ds Test', 'AYN Thor support remains experimental']:
    if phrase not in notes:
        raise SystemExit(f'D9-D10-01 FAIL: missing {phrase!r}')
print(f'D9-D10-01 PASS: {pkg} {prev_ver} ({prev_code}) → {ver} ({code}), in-place update and controller recovery copy match. Workflow outside notes unchanged.')
