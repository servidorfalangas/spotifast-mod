#!/usr/bin/env bash
# Pone el mod sobre una versión de Spotifast:
#
#   tools/mod-aplicar.sh SPOTIFAST VERSION
#
# SPOTIFAST es una copia (git) de crmne/spotifast y VERSION el commit o la
# etiqueta sobre el que va el mod. Si el mod ya no encaja, para con un error
# que dice en qué archivos.
set -euo pipefail

mod=$(cd "$(dirname "$0")/.." && pwd)
app=$1
target=$2
base=$(cat "$mod/UPSTREAM_BASE")

cd "$app"
git config user.name "spotifast-mod"
git config user.email "spotifast-mod@users.noreply.github.com"
git checkout -q -B mod "$base"
rm -rf src
cp -r "$mod/src" src
git add -A
git commit -q -m "Spotifast mod"
if ! git merge-base --is-ancestor "$target" "$base"; then
  if ! git rebase -q --onto "$target" "$base" mod; then
    files=$(git diff --name-only --diff-filter=U | paste -sd' ' -)
    git rebase --abort
    echo "::error::El mod no encaja con $target. Hay que arreglar: $files"
    exit 1
  fi
fi

old=$(mktemp -d)
for catalog in es.po spotifast.pot; do
  git show "$base:assets/i18n/$catalog" > "$old/$catalog"
  python3 "$mod/tools/mod-traducciones.py" \
    "$old/$catalog" "$mod/assets/i18n/$catalog" "assets/i18n/$catalog"
done
rm -rf "$old"
git add -A
git commit -q -m "Traducciones del mod"
git log --oneline -3
