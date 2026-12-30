#!/usr/bin/env bash
# Puts the cats together from PET_CATS_1 to 5, see docs/PETS.md. Forks don't have them, and build without.
set -eu
cd "$(dirname "$0")/.."
all="${PET_CATS_1:-}${PET_CATS_2:-}${PET_CATS_3:-}${PET_CATS_4:-}${PET_CATS_5:-}"
if [ -z "$all" ]; then
  echo "::notice::No cats here, building with Poring alone"
  [ "${1:-}" != "--needed" ] || { echo "::error::A release needs the secrets PET_CATS_1 to 5, see docs/PETS.md"; exit 1; }
  exit 0
fi
printf '%s' "$all" | base64 -d > assets/pets/cats.gspet
