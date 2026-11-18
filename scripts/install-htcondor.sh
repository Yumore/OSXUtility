#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
project_root=$(CDPATH= cd -- "$script_dir/.." && pwd -P)
exec cargo run --locked --release --manifest-path "$project_root/Cargo.toml" \
  -p app-htcondor-installer -- "$@"
