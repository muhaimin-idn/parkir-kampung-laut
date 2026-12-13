#!/bin/sh
set -eu

cd "$(dirname "$0")"
exec cargo run --locked --bin parkir-kampung-laut -- --operational --config konfig-gate.json "$@"
