interface MeterProps {
  label: string;
  value: number;
  max: number;
}

export function Meter({ label, value, max }: MeterProps) {
  return <meter aria-label={label} min={0} max={max} value={value} />;
}
