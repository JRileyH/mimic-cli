#!/bin/sh
# Fetch the server's OpenAPI spec into the test fixtures, so `cargo test` checks the mocks and the
# requests the command line sends against what the server says now. Needs no key.
set -eu
host="${MIMIC_HOST:-https://mimic.unlaunched.dev}"
here="$(cd "$(dirname "$0")/.." && pwd)"
curl -fsS "$host/api/openapi.json" -o "$here/tests/fixtures/openapi.json.new"
mv "$here/tests/fixtures/openapi.json.new" "$here/tests/fixtures/openapi.json"
echo "tests/fixtures/openapi.json from $host. Now: cargo test --test contract"
