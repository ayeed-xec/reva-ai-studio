# Haru-4B with a voice isolator on a researcher booking

Two Apache-2.0 models make up a robot's ears and voice:

- [Haru-4B](https://huggingface.co/higurashi-ai/Haru-4B) is a full-duplex speech-to-speech model. It listens and speaks at the same time, like a person on a phone call, in English, Spanish, Portuguese, German, French, Chinese, Japanese, Russian and Korean. It is a Qwen3.5-4B backbone with a causal audio codec. Every 133.3 ms (7.5 Hz) it takes one frame of the user's audio at 24 kHz and returns one frame of its own audio and text. The authors quote about 12 GB of GPU memory.
- [voice-isolator-v1-realtime](https://huggingface.co/inworld/voice-isolator) (58M parameters) removes noise, music and quieter voices from 48 kHz microphone audio as it streams. With 20 ms look-ahead it adds 63 ms of algorithmic latency.

The pipeline:

```
microphone 48 kHz -> voice-isolator-v1-realtime -> 24 kHz -> Haru-4B -> speaker 24 kHz
```

`haru_bench.py` measures how well this runs on a REVA GPU share. It reports per-frame latency, the real-time factor, GPU memory, and how many simultaneous conversations one share can hold in real time, with or without the isolator.

## Why not **Compute, My models**

**My models, Start on my booking** runs `vllm serve <folder>` with no further flags and talks to it through the OpenAI-style text gateway (`crates/plugins/studio-models/src/engine.rs`). Haru's architecture is `HaruForConditionalGeneration` and it speaks audio over a WebSocket, so that path cannot host it. Use a booked session instead, as below.

## Run the benchmark

1. Book a researcher share (**Compute**; one 48 GB slice is plenty) and open its session (JupyterLab).
2. In a JupyterLab terminal:

   ```bash
   git clone https://github.com/higurashi-ai/Haru ~/Haru
   pip install --user -e ~/Haru/haru inworld-voice-isolation
   git clone --depth 1 -b claude/bold-hypatia-vbfpyi https://github.com/ayeed-xec/reva-ai-studio ~/reva-ai-studio
   cd ~/reva-ai-studio/research/haru-4b
   ```

   If the session cannot clone this private repository, upload `haru_bench.py` through the JupyterLab file browser instead. Sessions reach public HTTPS only, which covers Hugging Face, GitHub and PyPI. The first run downloads about 9 GB of weights into `~/.cache/huggingface`.

3. Run Haru alone, then with the isolator in front:

   ```bash
   python haru_bench.py --sessions 1,2,4,8 --seconds 60 --out ~/haru-results/plain/bench.json
   ```

   ```bash
   python haru_bench.py --isolate --sessions 1,2,4,8 --seconds 60 --out ~/haru-results/isolated/bench.json
   ```

4. Optional: try Haru's faster Triton codec (`pip install --user triton`, then add `--codec triton`).
5. Listen to `reply.wav` in each results folder (download it from the JupyterLab file browser). `reply.txt` holds the words the model said, and `user_isolated.wav` holds what Haru heard after isolation.

To test real conditions, record a question in a noisy room (motors, fans, other people talking) and pass it with `--user-audio noisy_question.wav`. Compare the two runs' `reply.txt`. Other options:

- `--reference voice.wav`: the model's voice, 3 s to 3 min of one speaker you have the right to use.
- `--card card.txt`: a different character card.
- `--language ja`: another language.
- `--isolator-lookahead 0|2|4`: 0, 20 or 40 ms of look-ahead.

## Reading the results

| Field | Meaning | Good |
|---|---|---|
| `isolate_ms.p50` | The isolator's time for one 133 ms frame | A few ms |
| `step_ms.p50` | Isolator plus Haru for one conversation's frame | Well under 133 ms |
| `round_ms.p99` | One step of every conversation, 99th percentile | Under 133.3 ms, or audio stutters |
| `real_time_factor_p99` | `round_ms.p99 / 133.3` | Below 1.0; below 0.7 leaves room for network jitter |
| `late_rounds_percent` | Frames that missed the deadline | 0 % |
| `peak_gpu_memory_gib` | Memory the run held | Fits the 48 GB share |
| `max_sessions_in_real_time` | Most conversations one share kept up with | The capacity of one share for this setup |

Response latency as a person hears it is roughly one frame of buffering (133 ms), plus the isolator's 63 ms when it is on, plus `step_ms`, plus the network and audio device. Wired headsets help: the Haru authors measure 100 ms or more for Bluetooth.

The benchmark steps conversations one after another in one process, as `haru.server --max-sessions N` does. That measures one GPU process with no batching. For many users at once, Haru's vLLM-Omni backend (`vllm serve higurashi-ai/Haru-4B --omni`) batches conversations and is the one to measure next.

## Talking to it live

For a live demo on one GPU machine, with no portal change, follow [demo/DEMO.md](demo/DEMO.md): setup and start scripts, a REVA lab character, and a 10-minute run sheet.

`python -m haru.server --host 0.0.0.0` starts Haru's web demo on port 8998, but a booked session is reachable only on JupyterLab's port 8888. The demo's page also calls `/api/...` from the site root, so it cannot be put behind a sub-path proxy. A live voice demo needs one of:

- the admin running the demo on a GPU server and reaching it over an SSH tunnel (`ssh -L 8998:localhost:8998 ...`, then `http://localhost:8998`, where the browser allows the microphone);
- a portal change that gives a booked session its own hostname for a second port.

Do not use `--share`: it sends every conversation through Gradio's public tunnel. The demo server does not run the isolator; on a robot, put the isolator in the microphone path as `haru_bench.py` does (`IsolatedEar`).

## For physical AI

Haru gives a robot natural turn-taking: it can be interrupted, back-channels ("mm-hm") and answers within a frame or two. The isolator keeps the robot's own motors, the room, and people in the background from reaching it. It keeps the louder, nearer voice, which is usually the person facing the robot.

Haru is a pretrained base model, not an assistant. It does not reliably follow instructions or report facts, and it has no tool calls. Keep it as the robot's voice and ears, and put perception and decisions in other parts:

- **Perception:** a small vision model such as Cactus [Mirage](https://cactuscompute.com/blog/mirage). It has 51M parameters (about 22 MB), returns structured JSON of objects, text, masks and relations, and runs on a CPU or a phone NPU.
- **Decisions and actions:** a text model on the researcher tier that reads Mirage's JSON and Haru's transcript (`frame.text`) and calls the robot's actions.
- **Character:** put what the robot can see into Haru's card when a conversation starts, since Haru cannot read a vision feed itself.
