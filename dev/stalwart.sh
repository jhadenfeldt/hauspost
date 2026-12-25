#!/usr/bin/env bash
# Runs a disposable Stalwart server for development and integration tests.
#   dev/stalwart.sh up     start from scratch and provision test accounts
#   dev/stalwart.sh down   remove it
# Accounts (password "hauspost-<name>-pw"): alice, bob, carol @example.org
# IMAP is at 8993 and SMTP at 8465 (TLS), and at 8143 and 8587 (STARTTLS), with a self-signed
# certificate for localhost. With another HAUSPOST_STALWART_PORT, these move along with it.
# Shared mailbox: team@example.org, with alice as a member.
set -euo pipefail

NAME=${HAUSPOST_STALWART_NAME:-hauspost-stalwart}
IMAGE=${HAUSPOST_STALWART_IMAGE:-docker.io/stalwartlabs/stalwart:v1.3}
PORT=${HAUSPOST_STALWART_PORT:-8080}
ADMIN=admin:hauspost-admin-pw
BASE=http://127.0.0.1:$PORT

jmap() {
  curl -fsS -u "$ADMIN" -H 'Content-Type: application/json' "$BASE/jmap" -d \
    "{\"using\":[\"urn:ietf:params:jmap:core\",\"urn:stalwart:jmap\"],\"methodCalls\":[$1]}"
}
check() { # fail loudly on JMAP-level errors, which arrive as HTTP 200
  local out; out=$(jmap "$1")
  if grep -qE '"(notCreated|notUpdated)":\{"|\["error"' <<<"$out"; then
    echo "provisioning failed: $out" >&2; exit 1
  fi
  echo "$out"
}
wait_up() {
  for _ in $(seq 60); do
    curl -fsS -o /dev/null "$BASE/healthz/live" 2>/dev/null && return
    sleep 0.5
  done
  echo "Stalwart did not start; see: docker logs $NAME" >&2; exit 1
}
listener() {
  check "[\"x:NetworkListener/set\",{\"create\":{\"l\":{\"name\":\"$1\",\"protocol\":\"$2\",\"bind\":{\"[::]:$3\":true},\"useTls\":true,\"implicitTls\":false}}},\"0\"]" >/dev/null
}
user() {
  check "[\"x:Account/set\",{\"create\":{\"u\":{\"@type\":\"User\",\"name\":\"$1\",\"domainId\":\"$DOMAIN\",\"description\":\"$2\",\"credentials\":{\"0\":{\"@type\":\"Password\",\"secret\":\"hauspost-$1-pw\"}},\"memberGroupIds\":$3}}},\"0\"]" >/dev/null
}

case "${1:-up}" in
  down) docker rm -fv "$NAME" >/dev/null 2>&1 || true ;;
  up)
    docker rm -fv "$NAME" >/dev/null 2>&1 || true
    docker run -d --name "$NAME" -p "127.0.0.1:$PORT:8080" \
      -p "127.0.0.1:$((PORT + 913)):993" -p "127.0.0.1:$((PORT + 385)):465" \
      -p "127.0.0.1:$((PORT + 63)):143" -p "127.0.0.1:$((PORT + 507)):587" \
      -e STALWART_RECOVERY_ADMIN="$ADMIN" -e STALWART_PUBLIC_URL="$BASE" "$IMAGE" >/dev/null
    wait_up
    check '["x:Bootstrap/set",{"update":{"singleton":{"defaultHostname":"mail.example.org","defaultDomain":"example.org","requestTlsCertificate":false,"generateDkimKeys":false,"tracer":{"@type":"Stdout","ansi":false,"multiline":false,"enable":true,"level":"info","lossy":false,"events":{},"eventsPolicy":"exclude"}}}},"0"]' >/dev/null
    docker restart "$NAME" >/dev/null
    wait_up
    listener imap imap 143
    listener submission smtp 587
    docker restart "$NAME" >/dev/null # to open them
    wait_up
    DOMAIN=$(check '["x:Domain/get",{"properties":["id","name"]},"0"]' | sed -E 's/.*"id":"([^"]+)".*/\1/')
    TEAM=$(check "[\"x:Account/set\",{\"create\":{\"g\":{\"@type\":\"Group\",\"name\":\"team\",\"domainId\":\"$DOMAIN\",\"description\":\"Team\"}}},\"0\"]" | sed -E 's/.*"id":"([^"]+)".*/\1/')
    user alice "Alice Example" "{\"$TEAM\":true}"
    user bob "Bob Example" "{}"
    user carol "Carol Example" "{}"
    echo "Stalwart is up at $BASE" ;;
  *) echo "usage: $0 up|down" >&2; exit 2 ;;
esac
