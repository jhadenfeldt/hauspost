#!/usr/bin/env bash
# Creates the permanent signing key for releases and stores it in GitHub.
# Run it once. Works on a Mac, on Linux and on an Android phone with Termux.
# Needs openssl and the GitHub CLI, signed in with `gh auth login`.
set -euo pipefail

REPO=${1:-jhadenfeldt/hauspost}
KEY=$HOME/hauspost-signing-key.p12
PASSWORD=$HOME/hauspost-signing-password.txt

secrets=$(gh secret list --repo "$REPO") # also stops here when gh is not signed in
if grep -q '^HAUSPOST_KEYSTORE' <<<"$secrets"; then
  echo "$REPO already has a signing key. A new one would stop phones from updating." >&2; exit 1
fi
if [ -e "$KEY" ] || [ -e "$PASSWORD" ]; then
  echo "$KEY or $PASSWORD already exists. Not overwriting it." >&2; exit 1
fi

umask 077
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
openssl rand -hex 24 | tr -d '\n' > "$PASSWORD"
openssl req -x509 -newkey rsa:4096 -sha256 -days 18250 -nodes -subj /CN=Hauspost \
  -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
openssl pkcs12 -export -name hauspost -inkey "$work/key.pem" -in "$work/cert.pem" \
  -out "$KEY" -passout "file:$PASSWORD"

base64 < "$KEY" | tr -d '\n' | gh secret set HAUSPOST_KEYSTORE_BASE64 --repo "$REPO"
gh secret set HAUSPOST_KEYSTORE_PASSWORD --repo "$REPO" < "$PASSWORD"

echo
echo "Done. Now back up these two files, for example in your password manager:"
echo "  $KEY"
echo "  $PASSWORD"
echo "GitHub cannot show them again. Without them, no update can ever be installed over the app."
if [ -d "$HOME/storage/downloads" ]; then
  cp "$KEY" "$PASSWORD" "$HOME/storage/downloads/"
  echo "Copies are in Downloads. Delete those once they are backed up."
fi
