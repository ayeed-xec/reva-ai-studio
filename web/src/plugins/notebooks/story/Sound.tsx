import { useEffect, useState } from 'react';
import { Icon } from '../../../ui/Icon';
import type { CellOutput } from './kernel';

const HEIGHT = 44;
const SLOT = 4;

interface Playing {
  context: AudioContext;
  seconds: number;
}

async function play(data: string, onEnd: () => void): Promise<Playing> {
  const context = new AudioContext();
  const bytes = Uint8Array.from(atob(data), (letter) => letter.charCodeAt(0));
  const buffer = await context.decodeAudioData(bytes.buffer);
  const source = new AudioBufferSourceNode(context, { buffer });
  source.connect(context.destination);
  source.onended = onEnd;
  source.start();
  return { context, seconds: buffer.duration };
}

export function Sound({ sound }: { sound: Extract<CellOutput, { kind: 'audio' }> }) {
  const [playing, setPlaying] = useState<Playing | null>(null);
  const [part, setPart] = useState(0);
  const name = sound.title === '' ? 'the sound' : sound.title;

  useEffect(() => {
    if (playing === null) {
      return undefined;
    }
    let frame = 0;
    const follow = () => {
      setPart(playing.context.currentTime / playing.seconds);
      frame = requestAnimationFrame(follow);
    };
    frame = requestAnimationFrame(follow);
    return () => {
      cancelAnimationFrame(frame);
      void playing.context.close();
    };
  }, [playing]);

  const stop = () => {
    setPlaying(null);
    setPart(0);
  };

  return (
    <figure className="m-0 flex items-center gap-4 rounded-box bg-side py-2.5 pr-5 pl-2.5">
      <button
        type="button"
        aria-label={playing === null ? `Play ${name}` : `Stop ${name}`}
        className="flex size-10 shrink-0 items-center justify-center rounded-pill bg-ink text-bg hover:bg-action"
        onClick={() => {
          if (playing === null) {
            play(sound.data, stop).then(setPlaying, stop);
          } else {
            stop();
          }
        }}
      >
        {playing === null ? <Icon name="run" size={15} /> : <span aria-hidden="true" className="size-3 rounded-[3px] bg-current" />}
      </button>
      <svg
        aria-hidden="true"
        viewBox={`0 0 ${String(sound.wave.length * SLOT)} ${String(HEIGHT)}`}
        preserveAspectRatio="none"
        className="h-11 min-w-0 flex-1"
      >
        {sound.wave.map((loud, place) => {
          const height = Math.max(loud * HEIGHT, 2);
          return (
            <rect
              key={place}
              x={place * SLOT}
              y={(HEIGHT - height) / 2}
              width={SLOT - 1.5}
              height={height}
              rx="1"
              className={place / sound.wave.length < part ? 'fill-brand' : 'fill-line-strong'}
            />
          );
        })}
      </svg>
      <figcaption className="shrink-0 text-right text-sm text-ink">
        {sound.title}
        <span className="block text-xs text-muted tabular-nums">{`${sound.seconds.toFixed(1)} s`}</span>
      </figcaption>
    </figure>
  );
}
