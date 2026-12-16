import { useEffect } from "react";
import { Icon } from "./Icon";
import { useToasts, type Toast, type ToastTone } from "./toasts";

export const toastLifetimeMs = 6000;

const toneBorders: Record<ToastTone, string> = {
  ok: "border-l-ok",
  err: "border-l-err",
  info: "border-l-info",
};

function ToastMessage({
  toast,
  onDismiss,
}: {
  toast: Toast;
  onDismiss: (id: number) => void;
}) {
  useEffect(() => {
    const timer = window.setTimeout(() => {
      onDismiss(toast.id);
    }, toast.lifetimeMs ?? toastLifetimeMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, [toast.id, toast.lifetimeMs, onDismiss]);
  const action = toast.action;

  return (
    <li
      className={`flex items-start gap-3 rounded-box border border-l-4 border-line bg-bg px-3 py-2.5 text-sm text-ink shadow-raised motion-safe:animate-slide-in ${toneBorders[toast.tone]}`}
    >
      <p className="flex-1">{toast.message}</p>
      {action === undefined ? null : (
        <button
          type="button"
          onClick={() => {
            onDismiss(toast.id);
            action.run();
          }}
          className="rounded-box px-1 font-medium text-action hover:bg-hover"
        >
          {action.label}
        </button>
      )}
      <button
        type="button"
        aria-label="Dismiss notification"
        onClick={() => {
          onDismiss(toast.id);
        }}
        className="rounded-box p-0.5 text-muted hover:bg-hover hover:text-ink"
      >
        <Icon name="close" />
      </button>
    </li>
  );
}

export function Toaster() {
  const toasts = useToasts((state) => state.toasts);
  const dismiss = useToasts((state) => state.dismiss);
  return (
    <section
      aria-label="Notifications"
      className="fixed right-4 bottom-4 z-20 w-80 max-w-[calc(100vw-32px)]"
    >
      <ul role="status" className="flex flex-col gap-2">
        {toasts.map((toast) => (
          <ToastMessage key={toast.id} toast={toast} onDismiss={dismiss} />
        ))}
      </ul>
    </section>
  );
}
