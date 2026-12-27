#!/usr/bin/env bash
# Everything a debug GStream (GS=profile) is connected to outside of this PC, with the names of
# the hosts that must not be among them in Tor mode.
#   connections.sh demo.jellyfin.org
cd "$(dirname "$0")/.." || exit 1
pid=$(tr -d '\r\n ' < "target/${GS:-drive}/pid")
out=$(netstat -ano | tr -d '\r' | awk -v p="$pid" '$NF==p && $4 ~ /ESTABLISHED|SYN_SENT/ && $3 !~ /^(127\.|0\.0\.0\.0|\[::|\*)/ {print $1, $3, $4}' | sort -u)
echo "${out:-nothing}"
for h in "$@"; do
  for ip in $(powershell -NoProfile -c "[Net.Dns]::GetHostAddresses('$h').IPAddressToString" | tr -d '\r'); do
    grep -qF "$ip" <<< "$out" && { echo "DIRECT connection to $h ($ip)"; exit 1; }
  done
  echo "no connection to $h"
done
