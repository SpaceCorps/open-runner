#!/bin/bash
# Called over SSH in a private, disposable directory on the signing Mac.
set -euo pipefail
cd "$(dirname "$0")"
[[ "$(uname -sm)" == "Darwin arm64" ]]
printf '%s  mac-source.tar.gz\n' "$1" | shasum -a 256 -c -
mkdir source
tar -xzf mac-source.tar.gz -C source
(
  cd source
  export PATH="$HOME/.cargo/bin:$PATH"
  cargo test --locked --quiet
  cargo build --locked --release --quiet
  cp "${CARGO_TARGET_DIR:-target}/release/open-runner" ..
)
test "$(./open-runner --version)" = "open-runner ${2#v}"
lipo open-runner -verify_arch arm64
config="${MAC_SIGN_ENV_FILE:-$HOME/.spacecorps-asc/env}"
setting() {
  sed -nE "s/^[[:space:]]*(export[[:space:]]+)?$1[[:space:]]*=[[:space:]]*//p" "$config" |
    tail -1 | tr -d '\r' | sed -E "s/[[:space:]]*#.*$//; s/^[\"']//; s/[\"']$//"
}
team=$(setting TEAM_ID)
[[ "$team" =~ ^[A-Z0-9]{10}$ ]]
profile=$(setting NOTARY_PROFILE)
if [[ -n "$profile" ]]; then
  auth=(--keychain-profile "$profile")
else
  key=$(setting ASC_KEY_PATH)
  key=${key/#\~\//$HOME/}
  key=${key//\$HOME/$HOME}
  test -f "$key"
  auth=(--key "$key" --key-id "$(setting ASC_KEY_ID)" --issuer "$(setting ASC_ISSUER_ID)")
fi
identity=$(security find-identity -v -p codesigning | awk -v team="($team)" '/Developer ID Application:/ && index($0,team) && !seen++ {print $2}')
[[ "$identity" =~ ^[a-fA-F0-9]{40}$ ]]

# Use the logged-in desktop keychain. Never export the private key to CI.
domain="gui/$(id -u)"
label="tech.spacecorps.open-runner.sign.$$"
cat > sign.plist <<EOF
<plist version="1.0"><dict>
<key>Label</key><string>$label</string>
<key>WorkingDirectory</key><string>$PWD</string>
<key>ProgramArguments</key><array><string>/bin/bash</string><string>-c</string>
<string>/usr/bin/codesign --force --options runtime --timestamp --sign $identity open-runner >sign.log 2>&amp;1; echo \$? >status</string>
</array><key>RunAtLoad</key><true/>
</dict></plist>
EOF
launchctl bootstrap "$domain" "$PWD/sign.plist"
trap 'launchctl bootout "$domain/$label" >/dev/null 2>&1 || true' EXIT
for i in {1..300}; do [[ -s status ]] && break; sleep 1; done
[[ -s status && $(cat status) == 0 ]] || { cat sign.log >&2; exit 1; }
codesign --verify --strict -R="anchor apple generic and certificate leaf[subject.OU] = \"$team\"" open-runner
codesign -dv --verbose=4 open-runner 2>&1 | grep '^Timestamp='
ditto -c -k --keepParent open-runner submit.zip
xcrun notarytool submit submit.zip "${auth[@]}" --wait --timeout 30m --output-format json > result.json
test "$(plutil -extract status raw result.json)" = Accepted
codesign --verify --strict open-runner
shasum -a 256 open-runner | cut -d' ' -f1 > signed.sha256
