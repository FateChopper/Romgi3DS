#!/usr/bin/env bash
# Regression D7-D6-01. Use only a newly created synthetic fixture tree.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
binary=${1:-"$here/../app/target/debug/build/romgi/970679c2b05fbccf/out/romgi-970679c2b05fbccf"}
[[ -x $binary ]] || { echo "Missing test binary $binary" >&2; exit 2; }
root=$(mktemp -d -- "$here/d6-isolation.XXXXXXXXXX")
trap 'rm -rf -- "$root"' EXIT
export TMPDIR="$root" polluted="$root"
queue=backend::queue::tests::invalid_queue_does_not_replace_or_delete_saved_data
model=model::tests::lower_screen_startup_defaults_to_auto_and_persists_without_reconnecting

# exec keeps the process ID, so every invocation encounters an exact collision
# in the parent directory if the runner ever stops isolating it.
fixture='
set -eu
mkdir "$polluted/romgi-test-$$-0" "$polluted/romgi-nav-$$-0"
echo preserve > "$polluted/romgi-test-$$-0/marker"
echo "{\"activity_first\":true}" > "$polluted/romgi-nav-$$-0/preferences.json"
echo "$TMPDIR" >> "$polluted/paths"
exec "$@"
'
status=0
bash -c "$fixture" fixture "$binary" --exact "$queue" > "$root/control" 2>&1 || status=$?
[[ $status == 101 ]] && grep -Fq 'AlreadyExists' "$root/control" || { cat "$root/control"; exit 1; }
grep -F 'AlreadyExists' "$root/control"
echo "Control reproduced PID collision"
for n in 1 2; do
    "$here/run-host-tests.sh" bash -c "$fixture" fixture "$binary" --exact "$queue" "$model" | tee "$root/run"
    grep -Fq 'test result: ok. 2 passed' "$root/run"
    path=$(tail -n1 "$root/paths")
    [[ $path == "$root"/romgi-host.* && ! -e $path ]]
    [[ $(sort -u "$root/paths" | wc -l) == $((n+1)) ]]
    markers=("$root"/romgi-test-*/marker)
    [[ ${#markers[@]} == $((n+1)) ]]
    for f in "${markers[@]}"; do cmp "$f" <(echo preserve); done
    for f in "$root"/romgi-nav-*/preferences.json; do cmp "$f" <(echo '{"activity_first":true}'); done
    echo "Run $n passed, distinct TMPDIR cleaned and original markers preserved"
done
