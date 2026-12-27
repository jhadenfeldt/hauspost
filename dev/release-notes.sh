#!/usr/bin/env bash
# Prints the notes for a release: its part of CHANGELOG.md and, with the APK, how to check it.
# Usage: dev/release-notes.sh 0.15.0 [hauspost-0.15.0.apk]
set -euo pipefail
version=$1 apk=${2:-}
cd "$(dirname "$0")/.."
notes=$(awk -v v="$version" '/^## /{on = $2 == v; next} on' CHANGELOG.md | sed '/./,$!d')
if [ -z "$notes" ]; then
  echo "CHANGELOG.md says nothing about $version" >&2; exit 1
fi
echo "$notes"
[ -n "$apk" ] || exit 0
cat <<END

---

**Install:** download \`$(basename "$apk")\` below and open it, or add \`https://github.com/jhadenfeldt/hauspost\` in [Obtainium](https://obtainium.imranr.dev). Needs Android 10 or newer. Updating keeps your accounts and settings.

<details><summary>Check this download</summary>

| | |
| --- | --- |
| SHA-256 of the file | \`$(sha256sum "$apk" | cut -d' ' -f1)\` |
| SHA-256 of the signing certificate | \`c82c2395e784832efba0e434d574b3577dad80088c0c31079ca9bf341b26f011\` |
| Built from | ${GITHUB_SHA:-this commit} |

[How to check it](https://github.com/jhadenfeldt/hauspost#check-your-download)

</details>
END
