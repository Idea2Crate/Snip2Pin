#!/usr/bin/env bash
# Manual upgrade validation only. Never substitute this identity for Developer ID.
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted &&
   "${GITHUB_REPOSITORY:-}" == Idea2Crate/Snip2Pin && "${GITHUB_REF:-}" == refs/heads/main &&
   "${GITHUB_EVENT_NAME:-}" == workflow_dispatch ]] || {
  echo 'Requires manual GitHub-hosted validation on main.' >&2
  exit 2
}
: "${MACOS_SELF_SIGNED_P12_BASE64:?Missing distribution identity}"
: "${MACOS_SELF_SIGNED_P12_PASSWORD:?Missing distribution password}"
umask 077
work="$(mktemp -d "$RUNNER_TEMP/snip2pin-upgrade.XXXXXX")"
keychain="$work/upgrade.keychain-db"
cleanup() {
  status=$?
  if [[ -f "$keychain" ]]; then security delete-keychain "$keychain" || status=1; fi
  rm -rf "$work" || status=1
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
password="$(openssl rand -hex 32)"
printf '::add-mask::%s\n' "$password"
printf '%s' "$MACOS_SELF_SIGNED_P12_BASE64" | base64 --decode -o "$work/distribution.p12"
unset MACOS_SELF_SIGNED_P12_BASE64
security create-keychain -p "$password" "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$work/distribution.p12" -P "$MACOS_SELF_SIGNED_P12_PASSWORD" -k "$keychain" -x -T /usr/bin/codesign
unset MACOS_SELF_SIGNED_P12_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -k "$password" "$keychain" >/dev/null
security find-certificate -p "$keychain" | openssl x509 -outform der -out "$work/leaf.der"
echo "ddb41588f0366f7c4eb47bcb91c1bfa2c8e4fe7edc9f0450eb0c41f38badf86e  $work/leaf.der" | shasum -a 256 -c -
export SNIP2PIN_SIGN_KEYCHAIN="$keychain"
export SNIP2PIN_SIGN_IDENTITY=690E82CE65C364C2D08BD06026153BB0FB842AEB
for app in A/Snip2Pin.app B/Snip2Pin.app; do
  bash packaging/macos/signing.sh --sign "$app"
  codesign --verify --strict -R "=identifier \"io.github.Snip2Pin.Snip2Pin\" and certificate leaf = H\"$SNIP2PIN_SIGN_IDENTITY\"" "$app"
done
