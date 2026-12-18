#!/usr/bin/env bash
# Offline checks for the optional, gateway-only hardware encoder.
set -euo pipefail
chart="$(cd "$(dirname "$0")/.." && pwd)"
image="registry.example.com:5000/away@sha256:$(printf '%064d' 1)"
enabled=(--set video.enabled=true --set-string "video.image=$image")
off="$(helm template trial "$chart")"
if grep -Eq 'AWAY_H264_SOCKET|/run/away/video|nvidia.com/gpu|name: video' <<<"$off"; then
  echo "The default installation must run without an encoder or GPU." >&2
  exit 1
fi

helm lint "$chart" "${enabled[@]}"
on="$(helm template trial "$chart" "${enabled[@]}" \
  --set 'video.nodeSelector.encoder=nvenc,nodeSelector.tier=trusted' \
  --set 'tolerations[0].key=existing,tolerations[0].operator=Exists')"
gateway="$(awk '/^# Source: / {keep = $3 == "away/templates/gateway.yaml"} keep' <<<"$on")"
others="$(awk '/^# Source: / {keep = $3 != "away/templates/gateway.yaml"} keep' <<<"$on")"
if grep -Eq 'AWAY_H264_SOCKET|/run/away/video|nvidia.com/gpu|encoder: nvenc|name: video' <<<"$others"; then
  echo "Only the gateway may use video resources." >&2
  exit 1
fi

# Both ends use the same private socket. No change to ports or network rules.
test "$(grep -c 'name: AWAY_H264_SOCKET' <<<"$gateway")" -eq 2
test "$(grep -c 'value: /run/away/video/encode.sock' <<<"$gateway")" -eq 2
test "$(grep -c 'mountPath: /run/away/video' <<<"$gateway")" -eq 2
test "$(grep -c 'nvidia.com/gpu: 1' <<<"$gateway")" -eq 2
test "$(grep -c 'key: nvidia.com/gpu' <<<"$gateway")" -eq 1
test "$(grep -c 'readOnlyRootFilesystem: true' <<<"$gateway")" -eq 2
test "$(grep -c 'allowPrivilegeEscalation: false' <<<"$gateway")" -eq 2
test "$(grep -cF 'drop: [ALL]' <<<"$gateway")" -eq 2
test "$(grep -E '(containerPort|port|targetPort):' <<<"$on")" = "$(grep -E '(containerPort|port|targetPort):' <<<"$off")"
for expected in "$image" 'medium: Memory' 'sizeLimit: 1Mi' 'type: RuntimeDefault' 'type: Recreate' \
  'encoder: nvenc' 'key: existing' 'tier: trusted' 'kubernetes.io/arch: amd64' 'kubernetes.io/os: linux'; do
  grep -Fq "$expected" <<<"$gateway"
done

# The controller viewer gets its own temporary directory and no desktop socket.
both="$(helm template trial "$chart" "${enabled[@]}" --show-only templates/gateway.yaml \
  --set 'console.controllers[0].cidr=192.0.2.10/32,console.controllers[0].kvm=true,console.viewer.image=example.com/viewer:test')"
viewer="$(sed -n '/^        - name: ami-viewer$/,/^      volumes:$/p' <<<"$both")"
grep -Fq '/run/away/console' <<<"$viewer"
if grep -Eq 'AWAY_H264_SOCKET|/run/away/video|nvidia.com/gpu' <<<"$viewer"; then exit 1; fi

for invalid in '' 'example.com/away:latest' 'example.com/away@sha256:123' "${image}x"; do
  if helm template trial "$chart" --set video.enabled=true --set-string "video.image=$invalid" >/dev/null 2>&1; then
    echo "Unpinned video image accepted." >&2
    exit 1
  fi
done
if helm template trial "$chart" "${enabled[@]}" --set 'nodeSelector.kubernetes\.io/arch=arm64' >/dev/null 2>&1; then
  echo "Incompatible worker selector accepted." >&2
  exit 1
fi
if helm template trial "$chart" --set-string video.enabled=false --set-string "video.image=$image" >/dev/null 2>&1; then
  echo "video.enabled must be a boolean." >&2
  exit 1
fi
