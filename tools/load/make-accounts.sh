#!/usr/bin/env bash
set -euo pipefail

usage="usage: tools/load/make-accounts.sh <prefix> <count> <student|faculty> <directory> [password-directory-in-the-pod]"
prefix="${1:?$usage}"
count="${2:?$usage}"
persona="${3:?$usage}"
directory="${4:?$usage}"
pod_directory="${5:-/var/run/reva-studio-load}"

if ! [[ "$prefix" =~ ^[a-z][a-z0-9-]{0,30}$ ]]; then
  echo "prefix must be lower-case letters, digits and dashes, not '$prefix'" >&2
  exit 64
fi
if ! [[ "$count" =~ ^[1-9][0-9]*$ ]]; then
  echo "count must be a whole number above zero, not '$count'" >&2
  exit 64
fi
if [[ "$persona" != "student" && "$persona" != "faculty" ]]; then
  echo "persona must be student or faculty, not '$persona'" >&2
  exit 64
fi

if [ -e "$directory" ] && [ -n "$(ls -A "$directory" 2>/dev/null)" ]; then
  echo "$directory already exists and is not empty; give a new directory of its own, because the script makes it private (mode 0700)" >&2
  exit 73
fi
mkdir -p "$directory/passwords"
directory="$(cd "$directory" && pwd)"
chmod 700 "$directory" "$directory/passwords"
umask 077

: > "$directory/accounts.toml"
: > "$directory/identity-accounts.toml"
printf 'roll_number,name,email\n' > "$directory/roster.csv"
for seat in $(seq 1 "$count"); do
  name="$(printf '%s-%03d' "$prefix" "$seat")"
  username="$name@loadtest.invalid"
  password="$(head -c 18 /dev/urandom | base64 | tr -d '/+=')"
  printf '%s\n' "$password" > "$directory/passwords/$name"
  printf '[[account]]\nusername = "%s"\npassword = "%s"\n\n' "$username" "$password" >> "$directory/accounts.toml"
  printf '[[identity.accounts]]\nusername = "%s"\ndisplay_name = "Load Test %s"\npersona = "%s"\npassword_file = "%s/%s"\n\n' \
    "$username" "$name" "$persona" "$pod_directory" "$name" >> "$directory/identity-accounts.toml"
  printf '%s,Load Test %s,%s\n' "$(printf 'LOAD%s%03d' "${prefix//-/}" "$seat" | tr '[:lower:]' '[:upper:]')" "$name" "$username" >> "$directory/roster.csv"
done

echo "Wrote $count generated $persona accounts to $directory:"
echo "  accounts.toml           for studio-load (holds passwords; keep it here, delete it after the run)"
echo "  identity-accounts.toml  to append to the host's studio.toml"
echo "  roster.csv              to import into a test cohort"
echo "  passwords/              one file per account, for the Kubernetes secret mounted at $pod_directory"
