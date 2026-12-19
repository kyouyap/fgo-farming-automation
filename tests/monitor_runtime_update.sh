#!/bin/bash
# Runtime-only updates must not open, rewrite, or re-sign the GUI bundle.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/runtime-update.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
work="$tmp/project"
export HOME="$tmp/home"
export FGA_CARGO_LOG="$tmp/cargo.log"
app="$HOME/Applications/FGO 周回モニター.app"
mkdir -p "$work/scripts/monitor" "$work/.local" "$app/Contents" "$tmp/bin"
cp "$root/scripts/monitor/install.sh" "$work/scripts/monitor/"
printf 'untouched content\n' > "$app/Contents/test-marker"
cat > "$tmp/bin/cargo" <<'SH'
#!/bin/sh
printf '%s\n' "$*" >> "$FGA_CARGO_LOG"
SH
cat > "$tmp/bin/swiftc" <<'SH'
#!/bin/sh
exit 99
SH
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"
cd "$work"
bash scripts/monitor/install.sh --runtime-only
test -f "$FGA_CARGO_LOG"
grep -q -- '--bin fgo --bin farm-status' "$FGA_CARGO_LOG"
test "$(cat "$app/Contents/test-marker")" = 'untouched content'
test "$(find "$app" -type f | wc -l | tr -d ' ')" = 1
before="$(wc -l < "$FGA_CARGO_LOG")"
/usr/bin/perl -MFcntl=:flock -e '
    open(my $lock, ">>", $ARGV[0]) or die $!;
    flock($lock, LOCK_EX) or die $!;
    exit(system("/bin/bash", "scripts/monitor/install.sh", "--runtime-only") == 0 ? 1 : 0);
' "$work/.local/run.lock"
test "$before" = "$(wc -l < "$FGA_CARGO_LOG")"
echo 'Runtime-only update preserved the GUI and rejected a busy runner'
