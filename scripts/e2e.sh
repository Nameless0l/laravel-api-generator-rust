#!/usr/bin/env bash
set -euo pipefail

DATABASE="${1:-sqlite}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'cd "$ROOT" && rm -rf "$WORK"' EXIT

export CARGO_TARGET_DIR="$ROOT/target/e2e"
export CARGO_BUILD_BUILD_DIR="$ROOT/target/e2e"

cargo build --manifest-path "$ROOT/Cargo.toml" -p cargo-fullapi
FULLAPI="$CARGO_TARGET_DIR/debug/cargo-fullapi"

git clone --quiet --depth 1 --branch v0.2.0 https://github.com/laravel/rust "$WORK/app"
cd "$WORK/app"
cp .env.example .env
if [ "$DATABASE" = sqlite ]; then
  # Absolute path and WAL: the test harness of laravel-rust 0.2 needs both on Windows.
  APP="$(pwd -W 2>/dev/null || pwd)"
  sed -i.bak 's/"database-postgres"/"database-sqlite"/' Cargo.toml
  sed -i.bak \
    -e 's#^DB_CONNECTION=.*#DB_CONNECTION=sqlite#' \
    -e "s#^DATABASE_URL=.*#DATABASE_URL=sqlite://$APP/storage/app/database.sqlite?mode=rwc\&journal_mode=wal#" \
    .env
fi

cp "$ROOT/fixtures/blog.yaml" api-schema.yaml
"$FULLAPI" fullapi
"$FULLAPI" fullapi --schema="$ROOT/fixtures/library.yaml"
"$FULLAPI" fullapi --schema="$ROOT/fixtures/edges.yaml"
cp "$ROOT/fixtures/round_trip.rs" tests/

cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- key:generate
cargo run -- migrate:fresh --seed

AGAIN="$("$FULLAPI" fullapi --json --dry-run)"
AGAIN+="$("$FULLAPI" fullapi --schema="$ROOT/fixtures/library.yaml" --json --dry-run)"
AGAIN+="$("$FULLAPI" fullapi --schema="$ROOT/fixtures/edges.yaml" --json --dry-run)"
if grep -Eq '"action":"(create|update)"' <<< "$AGAIN"; then
  echo "a second run still has something to write" >&2
  exit 1
fi

echo "end to end check passed ($DATABASE)"
