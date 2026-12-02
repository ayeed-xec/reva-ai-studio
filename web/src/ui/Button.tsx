import type { ButtonHTMLAttributes } from 'react';
import { Link, type LinkProps } from 'react-router';

type ButtonVariant = 'primary' | 'secondary';

const shape =
  'inline-flex h-8 items-center justify-center gap-1.5 whitespace-nowrap rounded-box border px-3 text-sm font-medium no-underline disabled:cursor-not-allowed disabled:opacity-60';

const variants: Record<ButtonVariant, string> = {
  primary: 'border-action bg-action text-bg hover:border-action-hover hover:bg-action-hover',
  secondary: 'border-line-strong bg-bg text-ink hover:bg-hover',
};

interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'className' | 'style' | 'type'> {
  variant?: ButtonVariant;
  type?: 'button' | 'submit';
}

export function Button({ variant = 'secondary', type = 'button', ...props }: ButtonProps) {
  return <button type={type} className={`${shape} ${variants[variant]}`} {...props} />;
}

interface ButtonLinkProps extends Omit<LinkProps, 'className' | 'style'> {
  variant?: ButtonVariant;
}

export function ButtonLink({ variant = 'secondary', ...props }: ButtonLinkProps) {
  return <Link className={`${shape} ${variants[variant]}`} {...props} />;
}
