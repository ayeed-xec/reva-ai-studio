import argparse
import json
import os
import sys
from pathlib import Path

from reva_train.checks import Refused, inside, load_adapter, resume_adapter

BATCH_SIZE = 4
MAX_TOKENS = 512
LEARNING_RATE = 2e-4


def parse(argv):
    parser = argparse.ArgumentParser(prog="reva_train")
    parser.add_argument("--template", choices=("lora", "qlora"), required=True)
    parser.add_argument("--base-model", required=True)
    parser.add_argument("--dataset", required=True)
    parser.add_argument("--lora-rank", type=int, choices=(4, 8, 16, 32, 64), required=True)
    parser.add_argument("--epochs", type=int, choices=range(1, 11), required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--dataset-root", default=os.environ.get("REVA_DATASET_ROOT", "/data/datasets"))
    parser.add_argument("--recipe", choices=("standard", "student"), default="standard")
    parser.add_argument("--seq-len", type=int, choices=(256, 512, 1024), default=MAX_TOKENS)
    parser.add_argument("--micro-batch", type=int, choices=range(1, 5), default=BATCH_SIZE)
    parser.add_argument("--grad-accum", type=int, choices=range(1, 17), default=1)
    parser.add_argument("--max-steps", type=int, default=0)
    parser.add_argument("--minutes", type=int, default=0)
    parser.add_argument("--memory-cap-mib", type=int, default=0)
    parser.add_argument("--resume-adapter", default=None)
    parser.add_argument("--artefact-root", default=os.environ.get("REVA_ARTEFACT_ROOT", "/artefacts/finetune"))
    return parser.parse_args(argv)


def dataset_file(root, name):
    path = inside(root, name)
    path = path / "train.jsonl" if path.is_dir() else path
    if not path.is_file():
        raise Refused(f"dataset {name} was not found at {path}; it must be a train.jsonl file or a folder holding one")
    return path


def texts(path):
    rows = [json.loads(line)["text"] for line in path.read_text().splitlines() if line.strip()]
    if not rows:
        raise Refused(f"dataset file {path} has no rows; each line must be a JSON object with a text field")
    return rows


def model_source(name):
    local = Path(os.environ.get("REVA_MODEL_ROOT", "/data/models")) / name.rsplit("/", 1)[-1]
    return str(local) if local.is_dir() else name


def train(arguments, rows):
    import torch
    from peft import LoraConfig, get_peft_model, prepare_model_for_kbit_training
    from transformers import AutoModelForCausalLM, AutoTokenizer, BitsAndBytesConfig

    resume = (
        resume_adapter(arguments.artefact_root, arguments.resume_adapter, arguments.base_model, arguments.lora_rank)
        if arguments.resume_adapter
        else None
    )
    if not torch.cuda.is_available():
        raise Refused("no GPU is visible to the trainer")
    student = arguments.recipe == "student"
    if student:
        from reva_train.student import cap_memory

        cap_memory(torch, arguments.memory_cap_mib)
    source = model_source(arguments.base_model)
    tokenizer = AutoTokenizer.from_pretrained(source)
    tokenizer.pad_token = tokenizer.pad_token or tokenizer.eos_token
    quantised = arguments.template == "qlora"
    model = AutoModelForCausalLM.from_pretrained(
        source,
        dtype=torch.bfloat16,
        device_map={"": 0},
        quantization_config=BitsAndBytesConfig(
            load_in_4bit=True, bnb_4bit_compute_dtype=torch.bfloat16, bnb_4bit_quant_type="nf4"
        )
        if quantised
        else None,
    )
    if quantised:
        model = prepare_model_for_kbit_training(model, use_gradient_checkpointing=student)
    elif student:
        model.gradient_checkpointing_enable()
    model = (
        load_adapter(model, resume)
        if resume
        else get_peft_model(
            model,
            LoraConfig(
                r=arguments.lora_rank,
                lora_alpha=2 * arguments.lora_rank,
                lora_dropout=0.05,
                target_modules="all-linear",
                task_type="CAUSAL_LM",
            ),
        )
    )
    if student:
        from reva_train import student as recipe

        recipe.train(arguments, rows, model, tokenizer)
        return
    optimiser = torch.optim.AdamW([p for p in model.parameters() if p.requires_grad], lr=LEARNING_RATE)
    output = Path(arguments.output)
    model.train()
    for epoch in range(1, arguments.epochs + 1):
        total = 0.0
        for start in range(0, len(rows), BATCH_SIZE):
            batch = tokenizer(
                rows[start : start + BATCH_SIZE],
                return_tensors="pt",
                padding=True,
                truncation=True,
                max_length=MAX_TOKENS,
            ).to(0)
            labels = batch["input_ids"].masked_fill(batch["attention_mask"] == 0, -100)
            loss = model(**batch, labels=labels).loss
            loss.backward()
            optimiser.step()
            optimiser.zero_grad()
            total += loss.item()
        print(f"epoch {epoch}/{arguments.epochs} loss {total / -(-len(rows) // BATCH_SIZE):.4f}", flush=True)
        model.save_pretrained(output / "checkpoints" / f"epoch-{epoch}")
    model.save_pretrained(output / "adapter")
    tokenizer.save_pretrained(output / "adapter")


def main(argv):
    arguments = parse(argv)
    try:
        rows = texts(dataset_file(arguments.dataset_root, arguments.dataset))
        train(arguments, rows)
    except Refused as refusal:
        print(f"reva_train: {refusal}", file=sys.stderr)
        explain(arguments, str(refusal))
        return 2
    except Exception as error:
        explain(arguments, failure(error))
        raise
    return 0


def failure(error):
    if type(error).__name__ == "OutOfMemoryError":
        return "it needed more GPU memory than its share of the class GPU; choose a shorter sequence length or a smaller micro-batch"
    return f"{type(error).__name__}: {error}"[:400]


def explain(arguments, error):
    if arguments.recipe == "student":
        from reva_train.student import write_report

        write_report(arguments.output, {"error": error})


sys.exit(main(sys.argv[1:]))
