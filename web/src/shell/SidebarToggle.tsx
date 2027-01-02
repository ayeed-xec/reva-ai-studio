interface SidebarToggleProps {
  label: string;
  controls: string;
  collapsed: boolean;
  onToggle: () => void;
}

export function SidebarToggle({ label, controls, collapsed, onToggle }: SidebarToggleProps) {
  return (
    <button
      type="button"
      aria-label={label}
      aria-controls={controls}
      aria-expanded={!collapsed}
      title={label}
      onClick={onToggle}
      className="group/toggle hidden size-9 shrink-0 items-center justify-center rounded-pill text-ink hover:bg-bg hover:shadow-card focus-visible:outline-2 focus-visible:outline-action md:flex"
    >
      <span aria-hidden="true" className="relative block h-4 w-5.5 rounded-[5px] border-[1.5px] border-current">
        <span
          className={`absolute inset-y-[2px] left-[2px] rounded-[2px] motion-safe:transition-[width,background-color] motion-safe:duration-300 motion-safe:ease-out ${
            collapsed ? 'w-[3px] bg-muted group-hover/toggle:w-[7px]' : 'w-[7px] bg-action group-hover/toggle:w-[3px]'
          }`}
        />
      </span>
    </button>
  );
}
