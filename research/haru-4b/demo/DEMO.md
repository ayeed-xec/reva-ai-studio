# Haru demo for the director: run sheet

A 10-minute live demo of a human-like spoken conversation with Haru-4B, plus a look at robot vision, with no change to the portal. Haru runs on one of our GPU machines, and the presenter's laptop opens its page in a browser.

## What to have

- **A machine with an NVIDIA GPU of 12 GB or more**, Linux, internet access to GitHub, PyPI and Hugging Face. One GPU server the lab admin can reach over SSH is ideal.
- **A presenting laptop** with Chrome or Edge, the projector, and a **wired** headset or wired microphone and speakers. Bluetooth adds 100 ms or more, and Haru will hear itself through open laptop speakers.
- **A voice clip for Haru**: 10 to 60 seconds of one person speaking clearly, from a colleague who agrees to lend their voice. Haru ships with no voice. Never use the director's or anyone else's voice without their consent.

## Set up (the day before)

1. Copy this folder onto the GPU machine (`git clone -b claude/bold-hypatia-vbfpyi https://github.com/ayeed-xec/reva-ai-studio`, then `cd reva-ai-studio/research/haru-4b/demo`).
2. Run `./setup_demo.sh /path/to/voice.wav` once. It installs Haru in `~/haru-demo`, adds the **REVA lab** character, sets the voice and downloads the 9 GB of weights.
3. Start it: `./run_demo.sh`. Wait for the server to say it is ready. It listens only on that machine, at `http://localhost:8998`.
4. From the presenting laptop, open an SSH tunnel to the GPU machine and leave it open:

   ```bash
   ssh -N -L 8998:localhost:8998 <user>@<gpu-machine>
   ```

5. On the laptop open `http://localhost:8998`. The browser allows the microphone on `localhost`; it would not on a plain `http://<server-ip>` address.

If the GPU machine is the presenting machine itself, skip the tunnel. If no GPU machine can be used, a MacBook with Apple silicon can run Haru's native macOS app (`haru_mlx/swift` in the Haru repository) as a backup; rehearse on it the same way.

## Rehearse (do this at least twice)

- In the page: language **English**, character **REVA lab**, the default voice, then **Start**.
- Check that the latency figure on the page stays low. If speech stutters, close other GPU jobs on that machine.
- Talk for five minutes in the room you will present in, with the projector on. Adjust the headset volume so Haru never hears itself.
- If Haru waits too long before speaking or talks too much, try the character's **backchannel** setting or edit its situation text, then start again. How Haru behaves depends a lot on the card and the voice clip.

## The demo (about 10 minutes)

1. **Set the scene (1 min).** "This is a speech model running on our own GPU. It does not turn speech into text and back. It hears and speaks at the same time, every 133 milliseconds, like a person on a call."
2. **Just talk (3 min).** Say hello and ask Haru what it thinks a robot in this lab should do. Let it answer.
3. **Show what makes it human-like (3 min).**
   - **Interrupt it** mid-sentence: it stops and listens.
   - **Talk for a while** without pausing: it says "mm-hm" and "right" while you speak.
   - **Pause, then continue**: it waits instead of jumping in.
   - **Laugh or react**: it reacts in its tone of voice.
4. **Robot vision (2 min).** In a second tab open the Mirage page, `https://cactuscompute.com/blog/mirage`, and press **Start camera**. Point the laptop camera at a mug, a label or a person. Mirage names the objects, reads the text and outlines them, running inside the browser on the laptop with a 22 MB model.
5. **The plan (1 min).** Show the architecture diagram: microphone, voice isolator and Haru for listening and speaking; Mirage for seeing; a planner model on our GPU share for decisions and robot actions. Today's demo is the first two pieces; next is joining them on a robot.

## What not to claim

- Haru is a research base model. It holds a natural conversation, but it **does not reliably state facts or follow instructions**. Do not quiz it on facts or ask it to do tasks in front of the director.
- It speaks English, Spanish, Portuguese, German, French, Chinese, Japanese, Russian and Korean. **It does not speak Hindi or Kannada.**
- Haru cannot see. In the demo, voice and vision run side by side; joining them is the next step of the plan.
- The voice isolator is not in this demo. A wired headset keeps the room noise out instead.

## If something goes wrong

| What happens | Do this |
|---|---|
| The page does not load | Check the SSH tunnel is still open and `run_demo.sh` is still running |
| No microphone prompt | Open the page as `http://localhost:8998`, not an IP address |
| Haru repeats itself or goes silent | Press stop and start a new conversation |
| Audio stutters | Another job is using the GPU: stop it, or use a machine with a free GPU |
| Haru hears itself and talks to itself | Turn the speakers down or switch to the headset |
