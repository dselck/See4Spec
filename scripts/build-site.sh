#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

OUT_DIR="docs"
WITH_RESULTS=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)
      if [[ $# -lt 2 ]]; then
        echo "error: --out requires a directory argument" >&2
        exit 1
      fi
      OUT_DIR="$2"
      shift 2
      ;;
    --with-results)
      WITH_RESULTS=1
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/build-site.sh [--out <dir>] [--with-results]

Builds the See4Spec promotional static site and compiles the dogfooded demo
into <dir>/demo/.

Options:
  --out <dir>       Target output directory (default: docs)
  --with-results    Run workspace Rust + viewer tests to populate CI pass status
EOF
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      exit 1
      ;;
  esac
done

TMP_DIR=""
cleanup() {
  if [[ -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT

RESULTS_ARGS=()

if [[ "$WITH_RESULTS" -eq 1 ]]; then
  TMP_DIR="$(mktemp -d)"
  RUST_LOG="$TMP_DIR/cargo-test.log"
  RUST_CTRF="$TMP_DIR/rust-ctrf.json"
  PY_CTRF="$TMP_DIR/python-ctrf.json"
  VIEWER_JUNIT="$TMP_DIR/viewer-junit.xml"
  NODE_JUNIT="$TMP_DIR/node-junit.xml"

  echo "Running Rust workspace tests..."
  cargo test --workspace | tee "$RUST_LOG"
  python3 "$ROOT_DIR/scripts/cargo_test_to_ctrf.py" "$RUST_LOG" > "$RUST_CTRF"

  echo "Running Python script tests..."
  python3 "$ROOT_DIR/scripts/run_python_tests_ctrf.py" --out "$PY_CTRF"

  RESULTS_ARGS=(--results "$RUST_CTRF" --results "$PY_CTRF")

  VIEWER_RAN=0
  NODE_RAN=0
  if command -v node >/dev/null 2>&1; then
    if command -v pnpm >/dev/null 2>&1; then
      echo "Building viewer test bundles..."
      pnpm --dir viewer run test >/dev/null
    fi
    mapfile -t VIEWER_TEST_FILES < <(find viewer/dist/test-out -name '*.test.mjs' -type f 2>/dev/null | sort)
    if [[ "${#VIEWER_TEST_FILES[@]}" -gt 0 ]]; then
      echo "Running viewer tests (JUnit XML)..."
      node --test \
        --test-reporter=junit \
        --test-reporter-destination="$VIEWER_JUNIT" \
        "${VIEWER_TEST_FILES[@]}"
      VIEWER_RAN=1
    fi

    echo "Running npm wrapper and VS Code manifest tests (JUnit XML)..."
    node --test \
      --test-reporter=junit \
      --test-reporter-destination="$NODE_JUNIT" \
      npm/see4spec/bin/see4spec.test.js \
      editors/vscode/test/manifest.test.mjs
    NODE_RAN=1
  fi

  if [[ "$VIEWER_RAN" -eq 1 && "$NODE_RAN" -eq 1 ]]; then
    RESULTS_ARGS+=(--results "$VIEWER_JUNIT" --results "$NODE_JUNIT")
  else
    echo "note: node viewer/npm test suite not available; skipping --results to avoid partial verification badges" >&2
    RESULTS_ARGS=()
  fi
fi

# Resolve canonical paths so we know whether OUT_DIR is docs itself
mkdir -p "$OUT_DIR"
OUT_ABS="$(cd "$OUT_DIR" && pwd)"
DOCS_ABS="$(cd "$ROOT_DIR/docs" && pwd)"

if [[ "$OUT_ABS" != "$DOCS_ABS" ]]; then
  echo "Staging static site files into $OUT_DIR..."
  for asset in index.html guide.html styles.css app.js guide.js favicon.svg .nojekyll; do
    if [[ -f "$DOCS_ABS/$asset" ]]; then
      cp "$DOCS_ABS/$asset" "$OUT_ABS/$asset"
    fi
  done
fi

echo "Running strict dogfood architecture & trace check..."
cargo run --locked -p see4spec-cli -- check --strict --check-traces

rm -rf "$OUT_ABS/demo"
echo "Compiling dogfooded demo into $OUT_DIR/demo..."
cargo run --locked -p see4spec-cli -- build \
  --out "$OUT_ABS/demo" \
  --emit-json \
  --strict \
  "${RESULTS_ARGS[@]}"

echo "Generating docstring & schema reference into $OUT_DIR/reference.json..."
cargo run --locked -p see4spec-cli -- docs \
  --format json \
  --out "$OUT_ABS/reference.json"

touch "$OUT_ABS/.nojekyll"
echo "Site ready in $OUT_DIR"
