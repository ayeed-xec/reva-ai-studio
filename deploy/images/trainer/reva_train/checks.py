import json
from pathlib import Path


class Refused(Exception):
    pass


def inside(root, relative):
    root = Path(root).resolve()
    path = (root / relative).resolve()
    if root != path and root not in path.parents:
        raise Refused(f"{relative} is outside {root}")
    return path


def model_folder_name(name):
    return str(name).rstrip("/").rsplit("/", 1)[-1]


def resume_adapter(root, relative, base_model, rank):
    path = inside(root, relative)
    config_file = path / "adapter_config.json"
    if not config_file.is_file():
        raise Refused(f"the adapter to continue from was not found at {path}; it must be the adapter folder of a finished run")
    config = json.loads(config_file.read_text())
    trained_on = config.get("base_model_name_or_path") or ""
    if model_folder_name(trained_on) != model_folder_name(base_model):
        raise Refused(f"the adapter at {path} was trained on {trained_on or 'an unknown model'}, not {base_model}; continue it on the same base model")
    if config.get("r") != rank:
        raise Refused(f"the adapter at {path} has LoRA rank {config.get('r')}, not {rank}; continue it with the same rank")
    return path


def load_adapter(model, path):
    from peft import PeftModel

    return PeftModel.from_pretrained(model, str(path), is_trainable=True)
