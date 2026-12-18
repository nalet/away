#!/usr/bin/env bash
# Offline regression checks for the two independent opt-ins. No cluster or credentials.
set -euo pipefail
chart="$(cd "$(dirname "$0")/.." && pwd)"

helm lint "$chart"
default="$(helm template trial "$chart")"
if grep -Eq 'AWAY_MCP_|mcp-internal|ami-viewer|port: 623' <<<"$default"; then
  echo "The default chart must leave both features off." >&2
  exit 1
fi

settings='
address: away.example.com
signIn: {service: https://sign-in.example.com, client: away, secretName: login}
keeping: {enabled: false}
keptSecrets: {secretName: console-accounts}
mcp:
  enabled: true
  clients:
    - {client: workshop, machine: build-01, channel: kvm, write: false, open: false}
console:
  controllers:
    - {cidr: 192.0.2.10/32, kvm: true}
    - {cidr: 192.0.2.11/32, serial: true}
  viewer: {image: registry.example.com/ami:trial}
'
helm lint "$chart" -f - <<<"$settings"
with_console="$(helm template trial "$chart" -f - <<<"$settings")"
for expected in AWAY_MCP_CLIENTS AWAY_MCP_LISTEN https://trial-away-gateway:8084/internal/mcp \
    trial-away-mcp-auth trial-away-mcp-tls 'type: Recreate' 'name: ami-viewer' 'mountPath: /run/away/console'; do
  grep -Fq "$expected" <<<"$with_console"
done
if grep -Eq 'type: Localhost|localhostProfile:|Unconfined' <<<"$with_console"; then
  echo "An unspecified viewer seccomp profile must inherit RuntimeDefault." >&2
  exit 1
fi
profile="$(helm template trial "$chart" -f - --set console.viewer.seccompProfile=profiles/away-viewer.json <<<"$settings")"
test "$(grep -c 'type: Localhost' <<<"$profile")" -eq 1
grep -A25 'name: ami-viewer' <<<"$profile" | grep -Fq 'localhostProfile: "profiles/away-viewer.json"'
test "$(grep -c 'type: RuntimeDefault' <<<"$profile")" -eq "$(grep -c 'type: RuntimeDefault' <<<"$with_console")"
# Two different hosts, one port on each. A single union of ports is too broad.
rules="$(helm template trial "$chart" -f - --show-only templates/console.yaml <<<"$settings")"
grep -A2 '192\.0\.2\.10/32' <<<"$rules" | grep -q '443, protocol: TCP'
grep -A2 '192\.0\.2\.11/32' <<<"$rules" | grep -q '623, protocol: UDP'
test "$(grep -c 'protocol:' <<<"$rules")" -eq 2
serial="$(helm template trial "$chart" --set 'console.controllers[0].cidr=192.0.2.12/32,console.controllers[0].serial=true')"
if grep -Eq 'ami-viewer|AWAY_MCP_' <<<"$serial"; then
  echo "Serial alone must not start a viewer or expose MCP." >&2
  exit 1
fi

for invalid in 'console.controllers[0].cidr=192.0.2.0/24' 'console.viewer.image=' \
    'networkRules.enabled=false' 'mcp.clients[0].open=true' \
    'console.viewer.seccompProfile=Unconfined' 'console.viewer.seccompProfile=/absolute' \
    'console.viewer.seccompProfile=profiles/../other'; do
  if helm template trial "$chart" -f - --set "$invalid" <<<"$settings" >/dev/null 2>&1; then
    echo "Expected rejection of $invalid" >&2
    exit 1
  fi
done

# The release workflow runs this suite for every chart change.
bash "$chart/tests/video.sh"
