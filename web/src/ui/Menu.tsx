import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { Link } from 'react-router';
import { buttonClass, type ButtonSize, type ButtonVariant } from './Button';

export type MenuItem =
  | { kind?: 'action'; label: string; onSelect: () => void; disabled?: boolean; danger?: boolean }
  | { kind: 'link'; label: string; to: string };

interface MenuButtonProps {
  label: ReactNode;
  accessibleName?: string;
  items: readonly MenuItem[];
  header?: ReactNode;
  variant?: ButtonVariant;
  size?: ButtonSize;
  disabled?: boolean;
  align?: 'start' | 'end';
  buttonClassName?: string;
}

const itemClass =
  'flex w-full items-center rounded-box px-2.5 py-1.5 text-left text-sm text-ink no-underline outline-none hover:bg-hover focus-visible:bg-hover aria-disabled:cursor-not-allowed aria-disabled:text-muted aria-disabled:hover:bg-transparent';

export function MenuButton({
  label,
  accessibleName,
  items,
  header,
  variant = 'secondary',
  size = 'md',
  disabled = false,
  align = 'end',
  buttonClassName,
}: MenuButtonProps) {
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const button = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const focusFirst = useRef<'first' | 'last'>('first');

  const entries = () => [...(box.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const all = entries();
    (focusFirst.current === 'last' ? all.at(-1) : all[0])?.focus();
    const onPointer = (event: PointerEvent) => {
      if (event.target instanceof Node && wrap.current?.contains(event.target) !== true) {
        setOpen(false);
      }
    };
    document.addEventListener('pointerdown', onPointer);
    return () => {
      document.removeEventListener('pointerdown', onPointer);
    };
  }, [open]);

  function close(refocus: boolean) {
    setOpen(false);
    if (refocus) {
      button.current?.focus();
    }
  }

  function onButtonKey(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      focusFirst.current = event.key === 'ArrowUp' ? 'last' : 'first';
      setOpen(true);
    }
  }

  function onMenuKey(event: KeyboardEvent<HTMLDivElement>) {
    const all = entries();
    const at = all.findIndex((item) => item === document.activeElement);
    const move = (index: number) => {
      event.preventDefault();
      all[(index + all.length) % all.length]?.focus();
    };
    if (event.key === 'ArrowDown') {
      move(at + 1);
    } else if (event.key === 'ArrowUp') {
      move(at - 1);
    } else if (event.key === 'Home') {
      move(0);
    } else if (event.key === 'End') {
      move(all.length - 1);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (event.key === 'Tab') {
      close(false);
    }
  }

  return (
    <div ref={wrap} className="relative inline-flex">
      <button
        ref={button}
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-label={accessibleName}
        disabled={disabled}
        onKeyDown={onButtonKey}
        onClick={() => {
          focusFirst.current = 'first';
          setOpen((now) => !now);
        }}
        className={buttonClassName ?? buttonClass(variant, size)}
      >
        {label}
        <svg aria-hidden="true" viewBox="0 0 24 24" className="size-3.5 fill-none stroke-current stroke-2">
          <path d="M6 9l6 6 6-6" />
        </svg>
      </button>
      {open ? (
        <div
          ref={box}
          id={menuId}
          role="menu"
          tabIndex={-1}
          aria-label={accessibleName ?? (typeof label === 'string' ? label : undefined)}
          onKeyDown={onMenuKey}
          className={`absolute top-full z-40 mt-1 flex min-w-48 flex-col gap-px rounded-lg border border-line bg-bg p-1 shadow-pop motion-safe:animate-pop-in ${align === 'end' ? 'right-0' : 'left-0'}`}
        >
          {header === undefined ? null : (
            <div role="presentation" className="border-b border-line px-2.5 pt-1.5 pb-2 mb-1">
              {header}
            </div>
          )}
          {items.map((item) =>
            item.kind === 'link' ? (
              <Link
                key={item.label}
                role="menuitem"
                tabIndex={-1}
                to={item.to}
                onClick={() => {
                  close(false);
                }}
                className={itemClass}
              >
                {item.label}
              </Link>
            ) : (
              <button
                key={item.label}
                type="button"
                role="menuitem"
                tabIndex={-1}
                aria-disabled={item.disabled === true ? true : undefined}
                onClick={() => {
                  if (item.disabled === true) {
                    return;
                  }
                  close(true);
                  item.onSelect();
                }}
                className={`${itemClass} ${item.danger === true ? 'text-err' : ''}`}
              >
                {item.label}
              </button>
            ),
          )}
        </div>
      ) : null}
    </div>
  );
}
