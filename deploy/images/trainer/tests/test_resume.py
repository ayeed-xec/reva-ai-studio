import json
import sys
import tempfile
import types
import unittest
from pathlib import Path

from reva_train.checks import Refused, load_adapter, resume_adapter

BASE = "Qwen/Qwen2.5-1.5B-Instruct"


class ResumeAdapter(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.adapter = self.root / "0193a1b2" / "adapter"
        self.adapter.mkdir(parents=True)

    def write(self, base, rank):
        (self.adapter / "adapter_config.json").write_text(json.dumps({"base_model_name_or_path": base, "r": rank}))

    def test_an_adapter_trained_on_the_same_model_and_rank_is_resumed(self):
        self.write("/data/models/Qwen2.5-1.5B-Instruct", 16)
        self.assertEqual(resume_adapter(self.root, "0193a1b2/adapter", BASE, 16), self.adapter.resolve())

    def test_a_different_base_model_is_refused(self):
        self.write("meta-llama/Llama-3.2-1B", 16)
        with self.assertRaisesRegex(Refused, "same base model"):
            resume_adapter(self.root, "0193a1b2/adapter", BASE, 16)

    def test_a_different_rank_is_refused(self):
        self.write(BASE, 8)
        with self.assertRaisesRegex(Refused, "same rank"):
            resume_adapter(self.root, "0193a1b2/adapter", BASE, 16)

    def test_a_folder_outside_the_artefact_root_is_refused(self):
        with self.assertRaisesRegex(Refused, "outside"):
            resume_adapter(self.root, "../elsewhere/adapter", BASE, 16)

    def test_a_folder_without_an_adapter_is_refused(self):
        with self.assertRaisesRegex(Refused, "not found"):
            resume_adapter(self.root, "0193a1b2/adapter", BASE, 16)

    def test_the_adapter_is_loaded_trainable(self):
        calls = []
        peft = types.ModuleType("peft")
        peft.PeftModel = types.SimpleNamespace(
            from_pretrained=lambda model, path, **options: calls.append((model, path, options)) or "resumed"
        )
        sys.modules["peft"] = peft
        try:
            self.assertEqual(load_adapter("base", self.adapter), "resumed")
        finally:
            del sys.modules["peft"]
        self.assertEqual(calls, [("base", str(self.adapter), {"is_trainable": True})])


if __name__ == "__main__":
    unittest.main()
