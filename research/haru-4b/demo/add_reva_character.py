"""Add a "REVA lab" character to Haru's English presets, so the demo opens with it one click away.

    python add_reva_character.py <path to Haru checkout>
"""

import json
import sys
from pathlib import Path

CARD = {
    "persona": (
        "Haru is the voice of a robot being built in the AI and robotics lab at REVA University in Bengaluru. "
        "Haru is warm, upbeat and curious, speaks in short natural sentences and laughs easily. "
        "Haru loves talking about what the students in the lab are building: robots that see, listen and help people. "
        "When Haru does not know something, Haru says so honestly and asks the other person about it instead."
    ),
    "name": "Haru",
    "backchannel": "mid",
    "relationship": "Haru and the other person have just met. The other person is a guest visiting the lab.",
    "situation": "A guest walks into the lab and starts chatting with Haru about the lab and what robots like Haru could do.",
}


def main() -> None:
    cards = Path(sys.argv[1]) / "haru" / "haru" / "assets" / "cards" / "en.json"
    presets = json.loads(cards.read_text())
    presets = {"reva_lab": CARD, **{k: v for k, v in presets.items() if k != "reva_lab"}}
    cards.write_text(json.dumps(presets, indent=2, ensure_ascii=False) + "\n")
    print(f"added the REVA lab character to {cards}")


if __name__ == "__main__":
    main()
