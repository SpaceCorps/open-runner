#!/bin/sh
# Builds the app of the Task Manager page: RustTaskManager's own interface as WebAssembly, from the commit in
# web/taskmanager.rev, into web/public/. Run "pnpm build" in web/ afterwards. Needs Docker. The same commit gives the same
# bytes, which CI checks. RTM_REPOSITORY can name a clone to take the commit from.
set -eu
cd "$(dirname "$0")/.."
rev=$(tr -d '[:space:]' < web/taskmanager.rev)
repository=${RTM_REPOSITORY:-https://github.com/SpaceCorps/RustTaskManager}
# Rust 1.101.0
image=rust@sha256:6b610a3d7898d4531aee71ec90b7ac072f128c323e5719af8ff8a97fd1fbe663

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mount=
case $repository in
    http*) ;;
    *) mount="-v $(cd "$repository" && pwd):/repository:ro"; repository=/repository ;;
esac
# shellcheck disable=SC2086
docker run --rm $mount -v "$out":/out -e REV="$rev" -e REPOSITORY="$repository" -e OWNER="$(id -u):$(id -g)" "$image" sh -euc '
    git config --global --add safe.directory "*"
    git clone -q "$REPOSITORY" /src
    cd /src
    git checkout -q "$REV"
    rustup target add wasm32-unknown-unknown >/dev/null
    bindgen=$(sed -n "/^name = \"wasm-bindgen\"$/{n;s/version = \"\(.*\)\"/\1/p}" Cargo.lock)
    cargo install --quiet --locked wasm-bindgen-cli --version "$bindgen"
    sh packaging/web/build.sh /out
    gzip -9 -n /out/rtm_web_bg.wasm
    chown -R "$OWNER" /out
'

# The name holds a hash of the contents, so that browsers can keep the files for good.
hash=$(cat "$out/rtm_web.js" "$out/rtm_web_bg.wasm.gz" | sha256sum | cut -c1-12)
rm -rf web/public/assets/taskmanager-*
mkdir -p "web/public/assets/taskmanager-$hash"
cp "$out/rtm_web.js" "$out/rtm_web_bg.wasm.gz" "web/public/assets/taskmanager-$hash/"
chmod 644 web/public/assets/taskmanager-"$hash"/*
printf '// Written by scripts/taskmanager.sh.\nexport const folder = "/assets/taskmanager-%s";\n' "$hash" > web/public/taskmanager/build.js
echo "built RustTaskManager $rev into web/public/assets/taskmanager-$hash"
