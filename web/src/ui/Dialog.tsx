import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Button, type ButtonSize, type ButtonVariant } from './Button';
import { Field, TextArea } from './Field';

interface DialogProps {
  title: string;
  description?: ReactNode;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}

const focusable =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function Dialog({ title, description, onClose, children, wide = false }: DialogProps) {
  const titleId = useId();
  const descriptionId = useId();
  const box = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    box.current?.querySelector<HTMLElement>('input, textarea, select, button')?.focus();
    return () => {
      if (opener?.isConnected === true) {
        opener.focus();
      }
    };
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        closeRef.current();
        return;
      }
      if (event.key !== 'Tab' || box.current === null) {
        return;
      }
      const items = [...box.current.querySelectorAll<HTMLElement>(focusable)];
      const first = items[0];
      const last = items.at(-1);
      if (first === undefined || last === undefined) {
        return;
      }
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('keydown', onKey);
    };
  }, []);

  return (
    <div className="fixed inset-0 z-50 flex items-end justify-center bg-ink/45 p-4 backdrop-blur-[2px] motion-safe:animate-fade-in sm:items-center">
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description === undefined ? undefined : descriptionId}
        className={`flex max-h-[calc(100vh-32px)] w-full flex-col gap-4 overflow-y-auto text-left rounded-lg border border-line bg-bg p-5 shadow-pop motion-safe:animate-pop-in ${wide ? 'max-w-2xl' : 'max-w-md'}`}
      >
        <div className="flex flex-col gap-1">
          <h2 id={titleId} className="text-md font-semibold text-ink">
            {title}
          </h2>
          {description === undefined ? null : (
            <div id={descriptionId} className="text-sm text-muted">
              {description}
            </div>
          )}
        </div>
        {children}
      </div>
    </div>
  );
}

export function DialogActions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap justify-end gap-2 border-t border-line pt-4">{children}</div>;
}

interface ConfirmDialogProps {
  title: string;
  detail: ReactNode;
  confirm: string;
  dismiss?: string;
  busy?: boolean;
  danger?: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmDialog({
  title,
  detail,
  confirm,
  dismiss = 'Cancel',
  busy = false,
  danger = false,
  onConfirm,
  onClose,
}: ConfirmDialogProps) {
  return (
    <Dialog title={title} onClose={onClose}>
      <div className="text-sm text-text">{detail}</div>
      <DialogActions>
        <Button onClick={onClose}>{dismiss}</Button>
        <Button variant={danger ? 'danger' : 'primary'} busy={busy} onClick={onConfirm}>
          {confirm}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

interface ReasonDialogProps {
  title: string;
  detail?: ReactNode;
  label: string;
  hint?: string;
  confirm: string;
  required?: boolean;
  busy?: boolean;
  onConfirm: (reason: string) => void;
  onClose: () => void;
}

export function ReasonDialog({
  title,
  detail,
  label,
  hint,
  confirm,
  required = true,
  busy = false,
  onConfirm,
  onClose,
}: ReasonDialogProps) {
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>(undefined);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const text = reason.trim();
    if (required && text === '') {
      setError('Write a short reason first.');
      return;
    }
    onConfirm(text);
  };
  return (
    <Dialog title={title} description={detail} onClose={onClose}>
      <form className="flex flex-col gap-4" onSubmit={submit} noValidate>
        <Field label={label} {...(hint === undefined ? {} : { hint })} error={error}>
          {(control) => (
            <TextArea
              {...control}
              value={reason}
              required={required}
              onChange={(event) => {
                setReason(event.target.value);
                setError(undefined);
              }}
            />
          )}
        </Field>
        <DialogActions>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" busy={busy}>
            {confirm}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

interface ConfirmButtonProps {
  children: ReactNode;
  title: string;
  detail: ReactNode;
  confirm: string;
  dismiss?: string;
  onConfirm: () => void;
  disabled?: boolean;
  danger?: boolean;
  variant?: ButtonVariant;
  size?: ButtonSize;
  'aria-label'?: string;
}

export function ConfirmButton({
  children,
  title,
  detail,
  confirm,
  dismiss = 'Cancel',
  onConfirm,
  disabled = false,
  danger = false,
  variant = 'secondary',
  size = 'md',
  'aria-label': label,
}: ConfirmButtonProps) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        variant={variant}
        size={size}
        disabled={disabled}
        {...(label === undefined ? {} : { 'aria-label': label })}
        onClick={() => {
          setOpen(true);
        }}
      >
        {children}
      </Button>
      {open ? (
        <ConfirmDialog
          title={title}
          detail={detail}
          confirm={confirm}
          dismiss={dismiss}
          danger={danger}
          onConfirm={() => {
            setOpen(false);
            onConfirm();
          }}
          onClose={() => {
            setOpen(false);
          }}
        />
      ) : null}
    </>
  );
}
