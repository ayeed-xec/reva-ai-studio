import { Button } from '../../ui/Button';
import { useToasts } from '../../ui/toasts';

interface CopyBlockProps {
  label: string;
  text: string;
}

export function CopyBlock({ label, text }: CopyBlockProps) {
  const show = useToasts((state) => state.show);

  function copy() {
    navigator.clipboard.writeText(text).then(
      () => {
        show(`Copied the ${label.toLowerCase()}.`, 'ok');
      },
      () => {
        show(`Copying did not work. Select the ${label.toLowerCase()} and copy it by hand.`, 'err');
      },
    );
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-sm font-medium text-ink">{label}</h3>
        <Button size="sm" aria-label={`Copy the ${label.toLowerCase()}`} onClick={copy}>
          Copy
        </Button>
      </div>
      <pre className="overflow-x-auto whitespace-pre-wrap break-all rounded-box bg-side px-4 py-3 font-mono text-xs text-ink">
        {text}
      </pre>
    </div>
  );
}
