#!/bin/bash
# Makes rusty-music-ai.exe: the program given, with Whisper and its model behind it. Everything that is
# fetched has to be exactly what it was when this was written.
# bash tools/pack-ai.sh target/release/rusty-music.exe rusty-music-ai.exe
set -euo pipefail
exe=$1 out=$2
work=${AI_WORK:-target/ai}
mkdir -p "$work/parts"
fetch() { # url, file, SHA-256
  [ -f "$2" ] && echo "$3 *$2" | sha256sum -c --quiet 2>/dev/null && return
  curl -sSfL --retry 3 -o "$2" "$1"
  echo "$3 *$2" | sha256sum -c --quiet
}
fetch https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip "$work/whisper.zip" ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b
fetch https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin "$work/parts/ggml-large-v3-turbo-q5_0.bin" 394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2
# The tar of Windows reads zip as well; the one of Git does not.
/c/Windows/System32/tar.exe -xf "$work/whisper.zip" -C "$work"
cp "$work"/Release/{whisper-cli.exe,whisper.dll,ggml*.dll} "$work/parts/"
# The libraries of Visual C++, which not every PC has.
redist=$( (ls -d "/c/Program Files"*/"Microsoft Visual Studio/"*/*/VC/Redist/MSVC/14.*/x64 2>/dev/null || true) | awk -F/MSVC/ '{print $2 "\t" $0}' | sort -V | cut -f2 | tail -1)
cp "$redist"/Microsoft.VC*.CRT/{msvcp140,vcruntime140,vcruntime140_1}.dll "$redist"/Microsoft.VC*.OpenMP/vcomp140.dll "$work/parts/"
cp tools/LICENSE-WHISPER.txt "$work/parts/"
"$exe" --pack "$work/parts" "$out"
ls -l "$out"
