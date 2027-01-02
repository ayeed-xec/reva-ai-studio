import { Link } from 'react-router';

const linkClass = 'font-medium text-action underline-offset-2 hover:underline';

interface WarningLineProps {
  warnings: readonly string[];
  to: string;
  label?: string;
}

export function warningText(warnings: readonly string[]) {
  const [first] = warnings;
  if (first === undefined) {
    return null;
  }
  const more = warnings.length - 1;
  return more === 0 ? first : `${String(warnings.length)} warnings: ${first} and ${String(more)} more`;
}

export function WarningLine({ warnings, to, label = 'Open alerts' }: WarningLineProps) {
  const text = warningText(warnings);
  if (text === null) {
    return null;
  }
  return (
    <p role="status" className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 rounded-box bg-warn-bg px-4 py-2.5 text-sm text-warn">
      <span className="min-w-0 flex-1 basis-72 font-medium">{text}</span>
      {to.startsWith('#') ? (
        <a href={to} className={linkClass}>
          {label}
        </a>
      ) : (
        <Link to={to} className={linkClass}>
          {label}
        </Link>
      )}
    </p>
  );
}
