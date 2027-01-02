import { useId, useState, type ReactNode } from "react";
import { Button } from "../../ui/Button";
import { Pill, type PillTone } from "../../ui/Pill";

interface ConnectionRowProps {
  title: string;
  purpose: string;
  status: { label: string; tone: PillTone } | null;
  problem: string | null;
  children: ReactNode;
}

export function ConnectionRow({
  title,
  purpose,
  status,
  problem,
  children,
}: ConnectionRowProps) {
  const bodyId = useId();
  const [open, setOpen] = useState(false);
  return (
    <li className="px-6">
      <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-6 gap-y-2 py-4 sm:grid-cols-[minmax(0,1fr)_6.5rem_5.5rem]">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 className="text-base font-medium text-ink">{title}</h3>
          <p className="text-sm text-muted">{purpose}</p>
          {problem === null || open ? null : (
            <p role="alert" className="text-sm text-err">
              {problem}
            </p>
          )}
        </div>
        <div className="order-last col-span-2 sm:order-none sm:col-span-1">
          {status === null ? null : (
            <Pill tone={status.tone}>{status.label}</Pill>
          )}
        </div>
        <div className="justify-self-end">
          <Button
            size="sm"
            aria-expanded={open}
            aria-controls={bodyId}
            aria-label={`${open ? "Close" : "Edit"} ${title}`}
            onClick={() => {
              setOpen(!open);
            }}
          >
            {open ? "Close" : "Edit"}
          </Button>
        </div>
      </div>
      <div id={bodyId} hidden={!open} className="pt-2 pb-7">
        {children}
      </div>
    </li>
  );
}
