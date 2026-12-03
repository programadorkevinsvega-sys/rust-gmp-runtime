#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
python3 scripts/check-architecture-boundaries.py --self-test
python3 scripts/check-architecture-boundaries.py
python3 scripts/check-machine-processor-boundary.py --self-test
python3 scripts/check-machine-processor-boundary.py
python3 scripts/check-processor-scheduler-boundary.py
python3 scripts/check-stack-platform-boundary.py --self-test
python3 scripts/check-stack-platform-boundary.py
