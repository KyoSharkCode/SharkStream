#!/usr/bin/env bash
# Gathers the source code that goes with each release: the engine and the pieces of it whose
# license asks for their source (GPL and LGPL). See licenses/LEEME.md.
#
#   tools/fuentes.sh <version> <output folder>
#
# Nothing is pinned here: the versions are read from the engine itself (the submodule and the
# recipe of its prebuilt libraries), so they are always the ones that were built.
set -euo pipefail

version="$1"
mkdir -p "$2"
output="$(cd "$2" && pwd)"
root="$(cd "$(dirname "$0")/.." && pwd)"
engine="$root/motor/obs-studio"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

name="SharkStream-$version-Codigo-fuente-del-motor"
folder="$work/$name"
mkdir -p "$folder"

# pack <name> <repository> <commit or tag>: that exact version, compressed.
pack() {
  echo "== $1: $2 ($3)"
  git init -q "$work/git-$1"
  for attempt in 1 2 3; do
    git -C "$work/git-$1" fetch -q --depth 1 "$2" "$3" && break
    [ "$attempt" -lt 3 ] || { echo "Could not download $1" >&2; exit 1; }
    sleep $((attempt * 5))
  done
  git -C "$work/git-$1" archive --format=tar.gz --prefix="$1/" -o "$folder/$1.tar.gz" FETCH_HEAD
}

# value <file> <name>: the default of a parameter of a recipe ([string] $Version = '8.1.2').
value() {
  local found
  found="$(sed -nE "s/^ *\[string\] \\\$$2 = ['\"]([^'\"]+)['\"].*/\1/p" "$1" | head -1)"
  [ -n "$found" ] || { echo "$1 has no $2" >&2; exit 1; }
  echo "$found"
}

# The engine and its own submodules, at the commits it asks for.
pack "obs-studio-$(tr -d '[:space:]' < "$root/motor/version.txt")" \
  "$(git -C "$root" config -f .gitmodules submodule.motor/obs-studio.url)" \
  "$(git -C "$root" rev-parse HEAD:motor/obs-studio)"
modules="$work/git-obs-studio-$(tr -d '[:space:]' < "$root/motor/version.txt")"
git -C "$modules" show FETCH_HEAD:.gitmodules > "$work/gitmodules"
git config -f "$work/gitmodules" --get-regexp '\.path$' | while read -r key path; do
  pack "obs-studio-$(tr '/' '-' <<< "$path")" \
    "$(git config -f "$work/gitmodules" "${key%.path}.url")" \
    "$(git -C "$modules" rev-parse "FETCH_HEAD:$path")"
done

# The recipe of its libraries (how they are built, with their patches), and the libraries.
git -C "$modules" show FETCH_HEAD:CMakePresets.json > "$work/presets.json"
recipe="$(python3 - "$work/presets.json" <<'PY'
import json, sys

def find(value):
    if isinstance(value, dict):
        if "prebuilt" in value and "version" in value["prebuilt"]:
            return value["prebuilt"]["version"], value["qt6"]["version"]
        value = value.values()
    elif not isinstance(value, list):
        return None
    return next(filter(None, map(find, value)), None)

libraries, qt = find(json.load(open(sys.argv[1], encoding="utf-8")))
if libraries != qt:
    sys.exit("The libraries and Qt come from different recipes: pack both")
print(libraries)
PY
)"
pack "obs-deps-$recipe" https://github.com/obsproject/obs-deps "refs/tags/$recipe"
recipes="$work/recipes"
mkdir "$recipes"
tar -xzf "$folder/obs-deps-$recipe.tar.gz" -C "$recipes" --strip-components 1

for library in 99-ffmpeg 40-x264; do
  file="$recipes/deps.ffmpeg/$library.ps1"
  pack "$(value "$file" Name)-$(value "$file" Version)" "$(value "$file" Uri)" "$(value "$file" Hash)"
done
pack "qtbase-$(value "$recipes/deps.qt/qt6.ps1" Version)" https://github.com/qt/qtbase \
  "refs/tags/v$(value "$recipes/deps.qt/qt6.ps1" Version)"

lame="$recipes/deps.ffmpeg/60-lame.ps1"
archive="$(basename "$(value "$lame" Uri)")"
echo "== LAME: $(value "$lame" Uri)"
curl -fsSL --retry 3 -o "$folder/$archive" "$(value "$lame" Uri)"
expected="$(grep -oiE '[0-9a-f]{64}' "$recipes/deps.ffmpeg/checksums/$archive.win.sha256" | head -1)"
echo "${expected,,}  $folder/$archive" | sha256sum -c -

cp "$root/licenses/LEEME.md" "$folder/"
tar -cf "$output/$name.tar" -C "$work" "$name"
ls -l "$folder" "$output/$name.tar"
