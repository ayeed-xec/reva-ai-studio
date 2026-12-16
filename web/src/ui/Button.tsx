import type { ButtonHTMLAttributes } from 'react';
import { Link, type LinkProps } from 'react-router';

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'dangerOutline';
export type ButtonSize = 'sm' | 'md';

const shape =
  'relative inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-box border font-medium no-underline select-none motion-safe:active:translate-y-px disabled:cursor-not-allowed disabled:active:translate-y-0 aria-busy:cursor-progress';

const sizes: Record<ButtonSize, string> = {
  sm: 'h-7 px-2.5 text-xs',
  md: 'h-8 px-3 text-sm',
};

const mutedDisabled =
  'disabled:border-line-strong disabled:bg-hover disabled:text-muted disabled:shadow-none disabled:hover:border-line-strong disabled:hover:bg-hover';

const variants: Record<ButtonVariant, string> = {
  primary: `border-action bg-action text-bg shadow-card hover:border-action-hover hover:bg-action-hover ${mutedDisabled}`,
  secondary:
    'border-line-strong bg-bg text-ink shadow-card hover:border-muted/40 hover:bg-hover disabled:bg-canvas disabled:text-muted disabled:shadow-none disabled:hover:border-line-strong disabled:hover:bg-canvas',
  ghost: 'border-transparent bg-transparent text-ink hover:bg-hover disabled:text-muted disabled:hover:bg-transparent',
  dangerOutline:
    'border-err/40 bg-bg text-err shadow-card hover:border-err hover:bg-err-bg disabled:border-line-strong disabled:bg-canvas disabled:text-muted disabled:shadow-none disabled:hover:bg-canvas',
  danger: `border-err bg-err text-bg shadow-card hover:border-err-hover hover:bg-err-hover ${mutedDisabled}`,
};

export function buttonClass(variant: ButtonVariant = 'secondary', size: ButtonSize = 'md') {
  return `${shape} ${sizes[size]} ${variants[variant]}`;
}

export function Spinner({ className = 'size-3.5' }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={`inline-block shrink-0 animate-spin rounded-pill border-2 border-current border-r-transparent ${className}`}
    />
  );
}

interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'className' | 'style' | 'type'> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  busy?: boolean;
  type?: 'button' | 'submit';
}

export function Button({
  variant = 'secondary',
  size = 'md',
  busy = false,
  type = 'button',
  disabled,
  children,
  ...props
}: ButtonProps) {
  return (
    <button
      type={type}
      className={buttonClass(variant, size)}
      disabled={disabled === true || busy}
      aria-busy={busy ? true : undefined}
      {...props}
    >
      {busy ? <Spinner /> : null}
      {children}
    </button>
  );
}

interface ButtonLinkProps extends Omit<LinkProps, 'className' | 'style'> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

export function ButtonLink({ variant = 'secondary', size = 'md', ...props }: ButtonLinkProps) {
  return <Link className={buttonClass(variant, size)} {...props} />;
}
