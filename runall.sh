#!/bin/sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
SIMULATOR_PID=

cleanup() {
    if [ -n "${SIMULATOR_PID}" ] && kill -0 "${SIMULATOR_PID}" 2>/dev/null; then
        kill "${SIMULATOR_PID}" 2>/dev/null || true
        wait "${SIMULATOR_PID}" 2>/dev/null || true
    fi
}

trap cleanup EXIT INT TERM

echo "Menjalankan QPROX Simulator..."
(cd "${ROOT_DIR}/qprox-simulator" && cargo run --locked) &
SIMULATOR_PID=$!

PORT="${HOME}/.qprox-simulator/ttyQProx"
READY=0
for _ in $(seq 1 100); do
    if [ -e "${PORT}" ]; then
        READY=1
        break
    fi
    sleep 0.1
done

if [ "${READY}" -ne 1 ]; then
    echo "QPROX Simulator tidak membuat port ${PORT}" >&2
    exit 1
fi

echo "QPROX aktif di ${PORT}"
echo "Menjalankan aplikasi parkir..."
cd "${ROOT_DIR}"
cargo run --locked --bin parkir-kampung-laut -- \
    --operational --config konfig-gate.json "$@"
