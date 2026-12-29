set -eu
cd "$(dirname "$0")"
bash check.sh
python3 stress.py
rustfmt --edition=2021 --config skip_children=true stress.rs
rustc --edition 2021 --test --cfg 'target_os="android"' -Aexplicit_builtin_cfgs_in_flags stress.rs -o stress-check
timeout 30s ./stress-check --test-threads=1
