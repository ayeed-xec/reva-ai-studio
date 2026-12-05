#!/usr/bin/env bash
# One-time setup of the Haru-4B voice demo on a machine with an NVIDIA GPU (12 GB or more).
#
#   ./setup_demo.sh /path/to/voice.wav
#
# voice.wav: 10 to 60 seconds of one person speaking clearly, recorded with their consent.
# It becomes Haru's default English voice. Without it, upload a clip in the demo page instead.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
DEMO_DIR="${HARU_DEMO_DIR:-$HOME/haru-demo}"
HARU_COMMIT="69442f20726c72d72c43e8ed09328dfe2aec1772"  # the Haru version this kit was written against
VOICE="${1:-}"

mkdir -p "$DEMO_DIR"
cd "$DEMO_DIR"

if [ ! -d Haru ]; then
  git clone https://github.com/higurashi-ai/Haru
fi
git -C Haru checkout -q "$HARU_COMMIT"

if [ ! -d venv ]; then
  python3 -m venv venv
fi
venv/bin/pip install -q --upgrade pip
venv/bin/pip install -q -e ./Haru/haru

venv/bin/python "$HERE/add_reva_character.py" "$DEMO_DIR/Haru"

if [ -n "$VOICE" ]; then
  mkdir -p Haru/haru/haru/assets/voices
  venv/bin/python - "$VOICE" Haru/haru/haru/assets/voices/en.flac <<'EOF'
import sys
import soundfile as sf
from haru.audio import load_audio, prepare_reference
audio = prepare_reference(load_audio(sys.argv[1]))
sf.write(sys.argv[2], audio, 24000, format="FLAC")
print(f"default English voice: {len(audio) / 24000:.1f} s")
EOF
fi

# Download the weights now (about 9 GB), not in front of the audience.
venv/bin/python -c "from huggingface_hub import snapshot_download; print(snapshot_download('higurashi-ai/Haru-4B'))"
venv/bin/python -c "import torch; print('GPU:', torch.cuda.get_device_name(0) if torch.cuda.is_available() else 'none found')"
echo "Setup done. Start the demo with: $HERE/run_demo.sh"
