import { useState } from 'react';

const ACROSS = 24;
const DOWN = 9;
const GAP = 10;

function seedOf(text: string) {
  return Array.from(text).reduce((seed, letter) => (seed * 31 + (letter.codePointAt(0) ?? 0)) % 9973, 7);
}

function Pattern({ title }: { title: string }) {
  const seed = seedOf(title);
  return (
    <svg
      aria-hidden="true"
      viewBox={`0 0 ${String(ACROSS * GAP)} ${String(DOWN * GAP)}`}
      preserveAspectRatio="xMidYMid slice"
      className="size-full bg-side"
    >
      {Array.from({ length: ACROSS * DOWN }, (_, place) => {
        const x = place % ACROSS;
        const y = Math.floor(place / ACROSS);
        const wave = Math.sin((x * (1 + (seed % 5))) / 6 + seed) * Math.cos((y * (1 + (seed % 3))) / 3 + seed / 7);
        return (
          <circle
            key={place}
            cx={(x + 0.5) * GAP}
            cy={(y + 0.5) * GAP}
            r={1 + Math.abs(wave) * 2.6}
            className={wave > 0.55 ? 'fill-brand' : 'fill-line-strong'}
          />
        );
      })}
    </svg>
  );
}

export function LabCover({ lab, title }: { lab: string; title: string }) {
  const [drawn, setDrawn] = useState(true);
  return drawn ? (
    <img
      src={`/api/notebooks/lite/${lab}/files/cover.jpg`}
      alt=""
      loading="lazy"
      className="size-full bg-side object-cover"
      onError={() => {
        setDrawn(false);
      }}
    />
  ) : (
    <Pattern title={title} />
  );
}
