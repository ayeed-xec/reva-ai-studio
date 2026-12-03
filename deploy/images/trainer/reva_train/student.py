import json
import time
from pathlib import Path

LEARNING_RATE = 2e-4
LOSS_POINTS = 40
SAMPLE_TOKENS = 64
SAMPLE_CHARS = 400
MIB = 1024 * 1024


def cap_memory(torch, cap_mib):
    if cap_mib <= 0:
        return
    total = torch.cuda.get_device_properties(0).total_memory
    torch.cuda.set_per_process_memory_fraction(min(1.0, cap_mib * MIB / total), 0)


def packed(tokenizer, rows, seq_len):
    stream = []
    for row in rows:
        stream.extend(tokenizer(row, add_special_tokens=False)["input_ids"])
        stream.append(tokenizer.eos_token_id)
    blocks = [stream[start : start + seq_len] for start in range(0, len(stream) - seq_len + 1, seq_len)]
    return blocks or [stream[:seq_len]]


def thinned(points):
    if len(points) <= LOSS_POINTS:
        return points
    stride = len(points) / LOSS_POINTS
    return [points[int(index * stride)] for index in range(LOSS_POINTS - 1)] + [points[-1]]


def prompt_of(text):
    for marker in ("Answer:", "A:"):
        if marker in text:
            return text[: text.index(marker) + len(marker)]
    return text[: SAMPLE_CHARS // 2]


def sample(torch, model, tokenizer, rows):
    prompt = prompt_of(rows[0])
    model.eval()
    with torch.no_grad():
        encoded = tokenizer(prompt, return_tensors="pt").to(0)
        produced = model.generate(**encoded, max_new_tokens=SAMPLE_TOKENS, do_sample=False)
    answer = tokenizer.decode(produced[0][encoded["input_ids"].shape[1] :], skip_special_tokens=True)
    return {"prompt": prompt[:SAMPLE_CHARS], "answer": answer.strip()[:SAMPLE_CHARS]}


def train(arguments, rows, model, tokenizer):
    import bitsandbytes
    import torch

    deadline = time.monotonic() + arguments.minutes * 60 if arguments.minutes else None
    blocks = packed(tokenizer, rows, arguments.seq_len)
    optimiser = bitsandbytes.optim.PagedAdamW8bit(
        [p for p in model.parameters() if p.requires_grad], lr=LEARNING_RATE
    )
    started = time.monotonic()
    losses = []
    step = 0
    pending = 0
    model.train()
    finished = False
    for _ in range(arguments.epochs):
        for start in range(0, len(blocks), arguments.micro_batch):
            batch = torch.tensor(blocks[start : start + arguments.micro_batch], device=0)
            loss = model(input_ids=batch, labels=batch).loss / arguments.grad_accum
            loss.backward()
            pending += 1
            if pending < arguments.grad_accum:
                continue
            optimiser.step()
            optimiser.zero_grad()
            pending = 0
            step += 1
            losses.append({"step": step, "loss": round(loss.item() * arguments.grad_accum, 4)})
            print(f"step {step} loss {losses[-1]['loss']:.4f}", flush=True)
            out_of_time = deadline is not None and time.monotonic() >= deadline
            if (arguments.max_steps and step >= arguments.max_steps) or out_of_time:
                finished = True
                break
        if finished:
            break
    if pending:
        optimiser.step()
        optimiser.zero_grad()
    output = Path(arguments.output)
    model.save_pretrained(output / "adapter")
    tokenizer.save_pretrained(output / "adapter")
    minutes = max(1, round((time.monotonic() - started) / 60))
    final = f"; final loss {losses[-1]['loss']:.3f}" if losses else ""
    write_report(
        output,
        {
            "summary": f"Trained {step} steps on {len(blocks)} packed blocks in about {minutes} minutes{final}.",
            "loss": thinned(losses),
            "sample": sample(torch, model, tokenizer, rows),
        },
    )


def write_report(output, report):
    Path(output).mkdir(parents=True, exist_ok=True)
    (Path(output) / "report.json").write_text(json.dumps(report))
