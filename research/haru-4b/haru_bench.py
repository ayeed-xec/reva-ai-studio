"""Measure whether Haru-4B keeps up with real time on one GPU, and for how many conversations.

Haru is full duplex at 7.5 Hz: every 133.3 ms it takes 133.3 ms of the user's audio and must
return 133.3 ms of its own. A conversation keeps up only while each step takes less than one
frame. With several conversations served by one process, one round (a step of each) must fit in
one frame.

    python haru_bench.py --sessions 1,2,4,8 --seconds 60 --out results/haru_bench.json

It needs no microphone: the user's side is a WAV file (--user-audio) or, without one, silence
followed by a synthetic voice-like tone, so the model hears a turn and answers. The reply of the
first conversation is saved as reply.wav next to --out, with its text in reply.txt.

With --isolate, each conversation's microphone audio first goes through Inworld's streaming voice
isolator (voice-isolator-v1-realtime of inworld/voice-isolator, 48 kHz in, 20 ms look-ahead), as on a robot
in a noisy room. The isolator's time is counted in each step and also reported on its own; what
Haru heard is saved as user_isolated.wav.
"""

from __future__ import annotations

import argparse
import json
import platform
import statistics
import time
from pathlib import Path

import numpy as np
import torch

from scipy.signal import firwin, lfilter

from haru import DuplexConfig, DuplexSession, HaruModel
from haru.audio import load_audio, prepare_reference, save_audio
from haru.prompt import card_templates, render_card

SAMPLE_RATE = 24_000
FRAME = 3200
FRAME_SECONDS = FRAME / SAMPLE_RATE  # 0.1333 s
MIC_RATE = 48_000  # the voice isolator's rate; a microphone frame is 6400 samples


class Downsampler:
    """48 kHz to 24 kHz for pieces of any length: a low-pass FIR with state, then every other sample."""

    def __init__(self) -> None:
        self.taps = firwin(63, 0.45)
        self.state = np.zeros(len(self.taps) - 1)
        self.base = 0

    def __call__(self, audio: np.ndarray) -> np.ndarray:
        filtered, self.state = lfilter(self.taps, 1.0, audio, zi=self.state)
        out = filtered[(-self.base) % 2 :: 2]
        self.base += audio.shape[0]
        return out.astype(np.float32)


class IsolatedEar:
    """One conversation's microphone: isolate the voice, then hand Haru exactly one frame at a time.

    The isolator returns however many samples became final, so its output is queued and Haru gets
    silence until a whole frame is ready, as it would live.
    """

    def __init__(self, isolator) -> None:
        self.stream = isolator.stream()
        self.down = Downsampler()
        self.queue = np.zeros(0, dtype=np.float32)
        self.heard: list[np.ndarray] = []

    def __call__(self, mic: np.ndarray) -> np.ndarray:
        voice = np.asarray(self.stream.push(mic), dtype=np.float32).reshape(-1)
        self.queue = np.concatenate([self.queue, self.down(voice)])
        if self.queue.shape[0] >= FRAME:
            frame, self.queue = self.queue[:FRAME], self.queue[FRAME:]
        else:
            frame = np.zeros(FRAME, dtype=np.float32)
        self.heard.append(frame)
        return frame


def tone(seconds: float, pitch: float = 150.0, rate: int = SAMPLE_RATE) -> np.ndarray:
    """A voiced-sounding signal: a low pitch whose loudness moves like syllables."""
    t = np.arange(int(seconds * rate)) / rate
    return (0.2 * np.sin(2 * np.pi * pitch * t) * (1 + np.sin(2 * np.pi * 3 * t))).astype(np.float32)


def user_stream(path: str | None, frames: int, rate: int = SAMPLE_RATE) -> np.ndarray:
    if path:
        audio = load_audio(path, rate)
    else:
        audio = np.concatenate([np.zeros(rate, dtype=np.float32), tone(4.0, rate=rate)])
    total = frames * FRAME * rate // SAMPLE_RATE
    if audio.shape[0] < total:  # the user falls silent after the file ends
        audio = np.concatenate([audio, np.zeros(total - audio.shape[0], dtype=np.float32)])
    return audio[:total]


def default_card(language: str) -> str:
    return render_card(
        {
            "persona": "Haru is a friendly lab assistant at a university robotics lab. Haru is warm and curious.",
            "name": "Haru",
            "gender": "female",
            "other_name": "Sam",
            "relationship": "Sam is a researcher in the lab.",
            "situation": "Sam drops by the lab and starts a conversation.",
        },
        card_templates()["templates"][language],
    )


def percentile(values: list[float], q: float) -> float:
    ordered = sorted(values)
    index = min(len(ordered) - 1, max(0, round(q / 100 * (len(ordered) - 1))))
    return ordered[index]


def summary_ms(values: list[float]) -> dict[str, float]:
    return {
        "mean": statistics.fmean(values) * 1000,
        "p50": percentile(values, 50) * 1000,
        "p95": percentile(values, 95) * 1000,
        "p99": percentile(values, 99) * 1000,
        "max": max(values) * 1000,
    }


def sync(device: torch.device) -> None:
    if device.type == "cuda":
        torch.cuda.synchronize(device)


def run(model, sessions: int, frames: int, user: np.ndarray, card: str, reference, codec: str, seed: int, keep_reply: bool,
        isolator=None):
    device = model.device
    ears = [IsolatedEar(isolator) for _ in range(sessions)] if isolator is not None else None
    mic_frame = FRAME * (MIC_RATE if isolator is not None else SAMPLE_RATE) // SAMPLE_RATE
    convos = [
        DuplexSession(model, card, reference, DuplexConfig(seed=seed + i, codec_backend=codec, max_frames=frames + 1))
        for i in range(sessions)
    ]
    if device.type == "cuda":
        torch.cuda.reset_peak_memory_stats(device)

    starts = []
    reply_audio, reply_text = [], []
    for i, convo in enumerate(convos):
        sync(device)
        began = time.perf_counter()
        frame = convo.start()
        sync(device)
        starts.append(time.perf_counter() - began)
        if i == 0 and keep_reply:
            reply_audio.append(frame.audio)
            reply_text.append(frame.text)

    steps: list[float] = []
    isolating: list[float] = []
    rounds: list[float] = []
    for k in range(frames):
        chunk = user[k * mic_frame : (k + 1) * mic_frame]
        round_began = time.perf_counter()
        for i, convo in enumerate(convos):
            began = time.perf_counter()
            heard = chunk
            if ears is not None:
                heard = ears[i](chunk)  # back on the host, so the isolator's GPU work is finished
                isolating.append(time.perf_counter() - began)
            frame = convo.step(heard)  # returns audio on the host, so the GPU work is finished
            steps.append(time.perf_counter() - began)
            if i == 0 and keep_reply:
                reply_audio.append(frame.audio)
                reply_text.append(frame.text)
        rounds.append(time.perf_counter() - round_began)

    late = sum(1 for r in rounds if r > FRAME_SECONDS)
    result = {
        "sessions": sessions,
        "frames": frames,
        "conversation_seconds": frames * FRAME_SECONDS,
        "start_ms": summary_ms(starts),
        "step_ms": summary_ms(steps),
        "isolate_ms": summary_ms(isolating) if isolating else None,
        "round_ms": summary_ms(rounds),
        "real_time_factor_p50": percentile(rounds, 50) / FRAME_SECONDS,
        "real_time_factor_p99": percentile(rounds, 99) / FRAME_SECONDS,
        "late_rounds": late,
        "late_rounds_percent": 100 * late / frames,
        "keeps_up": percentile(rounds, 99) < FRAME_SECONDS,
        "peak_gpu_memory_gib": (torch.cuda.max_memory_allocated(device) / 2**30) if device.type == "cuda" else None,
    }
    reply = None
    if keep_reply:
        heard = np.concatenate(ears[0].heard) if ears is not None else None
        reply = (np.concatenate(reply_audio), "".join(reply_text), heard)
    return result, reply


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--model", default="higurashi-ai/Haru-4B", help="Hugging Face repository or local checkpoint folder")
    parser.add_argument("--device", default=None, help="torch device (default: cuda if available)")
    parser.add_argument("--sessions", default="1,2,4", help="comma-separated counts of simultaneous conversations")
    parser.add_argument("--seconds", type=float, default=60.0, help="length of each measured conversation")
    parser.add_argument("--warmup-frames", type=int, default=16, help="frames run first and not measured")
    parser.add_argument("--codec", choices=("torch", "triton", "auto"), default="torch", help="audio codec backend")
    parser.add_argument("--user-audio", help="WAV/FLAC of the user's side (default: synthetic)")
    parser.add_argument("--reference", help="voice clip for the model, 3 s to 3 min, one speaker (default: none)")
    parser.add_argument("--card", help="text file with a character card (default: a lab assistant)")
    parser.add_argument("--language", default="en")
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--isolate", action="store_true", help="clean the microphone with inworld/voice-isolator first")
    parser.add_argument("--isolator-lookahead", type=int, default=2, choices=(0, 2, 4), help="look-ahead in 10 ms frames")
    parser.add_argument("--out", default="haru_bench.json")
    args = parser.parse_args()

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    counts = [int(n) for n in args.sessions.split(",") if n.strip()]
    frames = max(1, round(args.seconds / FRAME_SECONDS))

    began = time.perf_counter()
    model = HaruModel.from_pretrained(args.model, device=args.device)
    sync(model.device)
    load_seconds = time.perf_counter() - began
    weights_gib = torch.cuda.memory_allocated(model.device) / 2**30 if model.device.type == "cuda" else None

    isolator = None
    if args.isolate:
        from inworld import voice_isolation  # pip install inworld-voice-isolation

        isolator = voice_isolation.VoiceIsolator(
            "voice-isolator-v1-realtime", device=model.device, mode="streaming", lookahead_frames=args.isolator_lookahead
        )

    card = Path(args.card).read_text() if args.card else default_card(args.language)
    reference = prepare_reference(load_audio(args.reference)) if args.reference else None
    user = user_stream(args.user_audio, frames, MIC_RATE if isolator is not None else SAMPLE_RATE)

    print(f"loaded {args.model} on {model.device} in {load_seconds:.1f} s; warming up", flush=True)
    run(model, 1, args.warmup_frames, user, card, reference, args.codec, args.seed, keep_reply=False, isolator=isolator)

    results = []
    for count in counts:
        print(f"measuring {count} conversation(s) x {frames} frames", flush=True)
        result, reply = run(model, count, frames, user, card, reference, args.codec, args.seed, keep_reply=(count == counts[0]), isolator=isolator)
        results.append(result)
        if reply is not None:
            save_audio(out.with_name("reply.wav"), reply[0])
            out.with_name("reply.txt").write_text(reply[1])
            save_audio(out.with_name("user.wav"), user, MIC_RATE if isolator is not None else SAMPLE_RATE)
            if reply[2] is not None:
                save_audio(out.with_name("user_isolated.wav"), reply[2])
        if not result["keeps_up"]:
            print(f"{count} conversation(s) fall behind real time; not trying more", flush=True)
            break

    device = model.device
    report = {
        "model": args.model,
        "device": str(device),
        "gpu": torch.cuda.get_device_name(device) if device.type == "cuda" else platform.processor() or "cpu",
        "gpu_total_gib": torch.cuda.get_device_properties(device).total_memory / 2**30 if device.type == "cuda" else None,
        "torch": torch.__version__,
        "codec": args.codec,
        "isolator": f"voice-isolator-v1-realtime, look-ahead {args.isolator_lookahead * 10} ms" if isolator else None,
        "frame_ms": FRAME_SECONDS * 1000,
        "load_seconds": load_seconds,
        "weights_gpu_memory_gib": weights_gib,
        "max_sessions_in_real_time": max((r["sessions"] for r in results if r["keeps_up"]), default=0),
        "runs": results,
    }
    out.write_text(json.dumps(report, indent=2))

    print(f"\n{report['gpu']} | load {load_seconds:.1f} s | budget {report['frame_ms']:.1f} ms per frame")
    print("| conversations | isolate p50 ms | step p50 ms | round p50 ms | round p99 ms | RTF p99 | late rounds | peak GiB | real time |")
    print("|---|---|---|---|---|---|---|---|---|")
    for r in results:
        peak = f"{r['peak_gpu_memory_gib']:.1f}" if r["peak_gpu_memory_gib"] is not None else "-"
        print(
            f"| {r['sessions']} | {r['isolate_ms']['p50'] if r['isolate_ms'] else 0:.1f} | {r['step_ms']['p50']:.1f} | {r['round_ms']['p50']:.1f} | {r['round_ms']['p99']:.1f} "
            f"| {r['real_time_factor_p99']:.2f} | {r['late_rounds_percent']:.1f}% | {peak} | {'yes' if r['keeps_up'] else 'no'} |"
        )
    print(f"\nwrote {out}, {out.with_name('reply.wav')} and {out.with_name('reply.txt')}")


if __name__ == "__main__":
    main()
