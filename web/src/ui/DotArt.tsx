interface DotArtProps {
  across: number;
  down: number;
  seed?: number;
}

const gap = 10;

function heightAt(x: number, y: number, seed: number) {
  const ridge = Math.sin(x * 0.34 + seed + Math.sin(y * 0.42 + seed) * 1.6) * Math.cos(y * 0.3 - x * 0.07 + seed * 0.5);
  return (ridge + 1) / 2;
}

export function DotArt({ across, down, seed = 1 }: DotArtProps) {
  return (
    <svg
      aria-hidden="true"
      viewBox={`0 0 ${String(across * gap)} ${String(down * gap)}`}
      preserveAspectRatio="xMidYMid slice"
      className="size-full"
    >
      {Array.from({ length: across * down }, (_, place) => {
        const x = place % across;
        const y = Math.floor(place / across);
        const height = heightAt(x, y, seed);
        return (
          <circle
            key={place}
            cx={(x + 0.5) * gap}
            cy={(y + 0.5) * gap}
            r={Number((0.5 + height * height * 3.4).toFixed(2))}
            className={height > 0.86 ? 'fill-brand' : height > 0.72 ? 'fill-action' : 'fill-muted/60'}
          />
        );
      })}
    </svg>
  );
}
