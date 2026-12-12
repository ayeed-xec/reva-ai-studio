import { useQuery } from '@tanstack/react-query';
import { useState, type RefObject } from 'react';
import { answerOf, studioApi } from '../../api/client';
import { useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { useToasts } from '../../ui/toasts';
import { writeNotebook } from './jupyter';

const PERMISSION = 'notebooks.view_student_versions';
const COPY_NAME = 'reference-solution.ipynb';

function codeOf(text: string): string[] {
  const parsed = JSON.parse(text) as { cells?: { cell_type?: string; source?: string | string[] }[] };
  return (parsed.cells ?? [])
    .filter((cell) => cell.cell_type === 'code')
    .map((cell) => (Array.isArray(cell.source) ? cell.source.join('') : (cell.source ?? '')));
}

interface SolutionButtonProps {
  lab: string;
  frame: RefObject<HTMLIFrameElement | null>;
  inBrowser: boolean;
}

export function SolutionButton({ lab, frame, inBrowser }: SolutionButtonProps) {
  const rights = useRights();
  const teaches = rights.everywhere(PERMISSION) || rights.batchesWith(PERMISSION).length > 0;
  const solution = useQuery({
    queryKey: ['notebooks', lab, 'solution'],
    queryFn: () => answerOf(studioApi.GET('/api/notebooks/labs/{lab}/solution', { params: { path: { lab } } })),
    enabled: teaches,
    retry: false,
    staleTime: Infinity,
  });
  const [open, setOpen] = useState(false);
  const show = useToasts((state) => state.show);
  if (!teaches || solution.data === undefined) {
    return null;
  }
  const text = solution.data.notebook;
  const close = () => {
    setOpen(false);
  };
  const runIt = () => {
    void writeNotebook(frame.current, COPY_NAME, text).then((written) => {
      show(
        written
          ? `Put the solution in ${COPY_NAME} in this notebook's files. Open it and press Run all to check the lab end to end.`
          : 'Wait for the notebook to open, then try again.',
        written ? 'ok' : 'info',
      );
    });
  };
  return (
    <>
      <Button
        onClick={() => {
          setOpen(true);
        }}
      >
        Show solution
      </Button>
      {open ? (
        <Dialog title="Reference solution" onClose={close}>
          <p className="text-sm text-muted">Only faculty and admins see this. Students never receive it.</p>
          <div className="flex max-h-[60vh] flex-col gap-2 overflow-y-auto">
            {codeOf(text).map((code, index) => (
              <pre
                key={index}
                className="overflow-x-auto rounded-box border border-line bg-side p-2 font-mono text-xs text-ink"
              >
                {code}
              </pre>
            ))}
          </div>
          <div className="flex justify-end gap-2">
            {inBrowser ? (
              <Button variant="primary" onClick={runIt}>
                Run with reference solution
              </Button>
            ) : null}
            <Button onClick={close}>Close</Button>
          </div>
        </Dialog>
      ) : null}
    </>
  );
}
