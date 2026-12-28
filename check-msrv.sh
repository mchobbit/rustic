#!/usr/bin/env bash
# Check that BackOtter's rustic still builds with Rust 1.85, which Debian 13
# has (1.85.1): run it after every rebase and every change of a dependency
# (BACKOTTER.md, "Rust 1.85").  For each Rust target given (default: this
# machine's, as build-backotter.sh picks it) it checks the code of the binary
# that build-backotter.sh builds, with cargo check, and for every platform
# that no locked package of that binary declares a newer Rust.
#
# Only the code for the targets named is compiled, so a run on a Mac says
# nothing about the Linux code that ships.  Before a push, run it on Linux.
#
# Exit: 0 if all is well and a Linux target was among them; 3 if all is well
# but none was; else another status.

set -euo pipefail

cd "$(dirname "$0")"
msrv=1.85 toolchain=1.85.1
cargo "+$toolchain" --version >/dev/null 2>&1 || {
    echo "check-msrv: no Rust $toolchain here: rustup toolchain install $toolchain" >&2
    exit 1
}
# cargo +1.85.1 runs another rustc if one is set, in the environment or in a
# cargo configuration, and any wrapper: name this one, and no wrapper (an
# empty one takes the place of a configured one).
unset CARGO_BUILD_RUSTC CARGO_BUILD_RUSTC_WRAPPER CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER RUSTC_BOOTSTRAP
RUSTC=$(rustc "+$toolchain" --print sysroot)/bin/rustc
export RUSTC RUSTC_WRAPPER="" RUSTC_WORKSPACE_WRAPPER=""
[[ $("$RUSTC" --version) == "rustc $toolchain "* ]] || {
    echo "check-msrv: $RUSTC isn't Rust $toolchain" >&2
    exit 1
}
command -v python3 >/dev/null || { echo "check-msrv: python3 is needed" >&2; exit 1; }

# cargo's resolver goes by this line: with a newer one, cargo update takes
# packages that need that Rust.
grep -qE "^rust-version = \"$msrv(\.[01])?\"" Cargo.toml || {
    echo "check-msrv: Cargo.toml's rust-version isn't $msrv" >&2
    exit 1
}

# The packages of the binary on any platform, mimalloc (musl's) included, and
# then the rust-version each declares.  Not every package in Cargo.lock: some
# are only for features this build leaves out (self-update), or for tests.
built=$(cargo "+$toolchain" tree --locked --target all --edges normal,build \
    --features mimalloc --prefix none --format '{p}')
cargo "+$toolchain" metadata --locked --format-version 1 --features mimalloc |
    BUILT=$built python3 -c '
import json, os, sys

toolchain = sys.argv[1]
number = lambda v: tuple(int(n) for n in (v + ".0.0").split(".")[:3])
built = {tuple(line.split()[:2]) for line in os.environ["BUILT"].splitlines() if line}
packages = {(p["name"], "v" + p["version"]): p for p in json.load(sys.stdin)["packages"]}
if not built or built - set(packages):
    sys.exit(f"check-msrv: cargo tree and cargo metadata differ: {sorted(built - set(packages))}")
newer = [p for key, p in sorted(packages.items()) if key in built
         and number(p["rust_version"] or "1.0") > number(toolchain)]
for p in newer:
    name, version, rust = p["name"], p["version"], p["rust_version"]
    print(f"check-msrv: {name} {version} declares Rust {rust}", file=sys.stderr)
if newer:
    sys.exit("check-msrv: take older releases (BACKOTTER.md, \"Rust 1.85\")")
print(f"check-msrv: {len(built)} packages, none declares a Rust newer than {toolchain}")
' "$toolchain"

targets=("$@")
if [[ ${#targets[@]} -eq 0 ]]; then
    host=$("$RUSTC" -vV | sed -n 's/^host: //p')
    musl=${host/-linux-gnu/-linux-musl}
    # The musl target that build-backotter.sh builds, if this toolchain has it.
    [[ -d ${RUSTC%/bin/rustc}/lib/rustlib/$musl/lib ]] && host=$musl
    targets=("$host")
fi
linux=
for t in "${targets[@]}"; do
    [[ $t != *-linux-* ]] || linux=yes
    features=()
    [[ $t == *-linux-musl* ]] && features=(--features mimalloc)
    # A package can need a newer Rust than it declares, or declare none.
    # The +"${...}" is for macOS's bash 3.2, where an empty array is unset.
    env -u PROJECT_VERSION cargo "+$toolchain" check --locked --bin rustic \
        --target "$t" ${features[@]+"${features[@]}"}
    echo "check-msrv: $t builds with Rust $toolchain"
done
[[ -n $linux ]] || {
    echo "check-msrv: NOT CHECKED: the Linux code, which ships; run this on a Linux host before a push (exit 3)" >&2
    exit 3
}
