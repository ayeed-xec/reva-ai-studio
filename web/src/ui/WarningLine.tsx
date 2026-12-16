import { Link } from "react-router";

const linkClass = "font-medium text-action underline-offset-2 hover:underline";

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
  const count =
    warnings.length === 1 ? "1 warning" : `${String(warnings.length)} warnings`;
  return `${count}: ${first}${more > 0 ? ` and ${String(more)} more` : ""}`;
}

export function WarningLine({
  warnings,
  to,
  label = "Open alerts",
}: WarningLineProps) {
  const text = warningText(warnings);
  if (text === null) {
    return null;
  }
  return (
    <p
      role="status"
      className="flex flex-wrap items-center gap-x-2 rounded-box bg-warn-bg px-3 py-2 text-sm text-warn"
    >
      <span className="font-semibold">{text}</span>
      {to.startsWith("#") ? (
        <a href={to} className={linkClass}>
          → {label}
        </a>
      ) : (
        <Link to={to} className={linkClass}>
          → {label}
        </Link>
      )}
    </p>
  );
}
