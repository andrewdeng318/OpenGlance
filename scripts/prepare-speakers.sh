#!/bin/sh
# Stage the optional macOS 14+ speaker helper and Sortformer weights outside git.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
DEST="$ROOT/src-tauri/resources/speakers"
MODEL_NAME="Sortformer_v2.1.mlmodelc"
SWIFT="$ROOT/src-tauri/src/platform/speakers"
CACHE="${OPENGLANCE_SPEAKER_CACHE:-$HOME/.cache/openglance/speakers}"

echo "Building OpenGlanceSpeakers"
( cd "$SWIFT" && swift build -c release --product OpenGlanceSpeakers )
HELPER=
# shellcheck disable=SC2044
for candidate in $(find "$SWIFT/.build" \( -path '*release*' -o -path '*Release*' \) -type f -name OpenGlanceSpeakers ! -path '*.dSYM/*'); do
  if [ -z "$HELPER" ] || [ "$candidate" -nt "$HELPER" ]; then
    HELPER=$candidate
  fi
done
if [ -z "$HELPER" ]; then
  echo "OpenGlanceSpeakers executable was not produced." >&2
  exit 1
fi
mkdir -p "$DEST" "$CACHE"
cp -f "$HELPER" "$DEST/OpenGlanceSpeakers"
chmod 755 "$DEST/OpenGlanceSpeakers"
codesign --force --sign - "$DEST/OpenGlanceSpeakers" >/dev/null
file "$DEST/OpenGlanceSpeakers" | grep -q executable

MODEL_SRC=${OPENGLANCE_SPEAKER_MODEL:-}
if [ -z "$MODEL_SRC" ] && [ -f "$CACHE/$MODEL_NAME/coremldata.bin" ]; then
  MODEL_SRC="$CACHE/$MODEL_NAME"
fi
if [ ! -f "${MODEL_SRC:-}/coremldata.bin" ]; then
  if command -v hf >/dev/null 2>&1; then
    hf download FluidInference/diar-streaming-sortformer-coreml "v3/fp16/$MODEL_NAME" --local-dir "$CACHE/hf"
  elif command -v huggingface-cli >/dev/null 2>&1; then
    huggingface-cli download FluidInference/diar-streaming-sortformer-coreml "v3/fp16/$MODEL_NAME" --local-dir "$CACHE/hf"
  else
    echo "Set OPENGLANCE_SPEAKER_MODEL to a Sortformer_v2.1.mlmodelc directory, or install the hf CLI." >&2
    exit 1
  fi
  MODEL_SRC=
  for candidate in $(find "$CACHE/hf" -type d -name "$MODEL_NAME"); do
    MODEL_SRC=$candidate
    break
  done
fi
test -f "$MODEL_SRC/coremldata.bin"
if [ "$MODEL_SRC" != "$CACHE/$MODEL_NAME" ]; then
  rm -rf "$CACHE/$MODEL_NAME"
  cp -cR "$MODEL_SRC" "$CACHE/$MODEL_NAME" 2>/dev/null || cp -R "$MODEL_SRC" "$CACHE/$MODEL_NAME"
fi
rm -rf "$DEST/$MODEL_NAME"
cp -cR "$CACHE/$MODEL_NAME" "$DEST/$MODEL_NAME" 2>/dev/null || cp -R "$CACHE/$MODEL_NAME" "$DEST/$MODEL_NAME"
test -f "$DEST/$MODEL_NAME/coremldata.bin"
echo "Speaker helper staged in $DEST"
