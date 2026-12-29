#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
python3 - <<'PY'
from pathlib import Path
src = Path('../romgi/src')
android = (src / 'android.rs').read_text()
pres = (src / 'android/presentation.rs').read_text()
model = (src / 'model.rs').read_text()
def extract(s, a, b):
    i = s.index(a)
    return s[i:s.index(b, i)]
Path('real.rs').write_text(
    extract(model, '#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum Role', '\n}\n')+'\n}\n'+
    extract(model, '#[derive(Clone, Copy, Debug, PartialEq)]\n#[cfg_attr(not(target_os = "android"), allow(dead_code))]\npub enum Key', '\n}\n')+'\n}\n'+
    'impl Session {\n'+extract(android,'    fn role(&mut self, id:', '\n// SAFETY: AndroidApp')+'\n'+
    extract(android,'fn gesture(x:','#[derive(Default)]')+'\n'+
    pres[pres.index('struct Worker {'):])
PY
rustc --version
sha256sum ../romgi/src/{android.rs,android/presentation.rs,display.rs} real.rs
rustc --edition 2021 --test --cfg 'target_os="android"' -Aexplicit_builtin_cfgs_in_flags harness.rs -o checks
timeout 15s ./checks --test-threads=1
