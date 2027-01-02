import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent } from 'react';
import { Button } from '../../ui/Button';
import { controlShape, Field } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import {
  importRoster,
  previewRoster,
  type CohortSummary,
  type RosterRoute,
} from './api';
import { students } from './describe';
import { refreshRoster } from './refreshRoster';
import { RosterReportView } from './RosterReportView';

interface ChosenFile {
  name: string;
  text: string;
}

function readText(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      resolve(typeof reader.result === 'string' ? reader.result : '');
    };
    reader.onerror = () => {
      reject(new Error(`${file.name} could not be read. Choose the file again.`));
    };
    reader.readAsText(file);
  });
}

const fileInput = `${controlShape} cursor-pointer py-1.5 file:mr-3 file:h-8 file:cursor-pointer file:rounded-pill file:border-0 file:bg-bg file:px-3.5 file:text-sm file:font-medium file:text-ink`;

const template = `data:text/csv;charset=utf-8,${encodeURIComponent('roll_number,name,email\n21CS001,Asha Rao,asha@reva.edu.in\n')}`;

function useRosterImport(cohort: CohortSummary, route: RosterRoute, onImported: () => void) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const preview = useMutation({
    mutationFn: (file: ChosenFile) => previewRoster(cohort.id, file.text, route),
  });
  const save = useMutation({
    mutationFn: (file: ChosenFile) => importRoster(cohort.id, file.text, route),
    onSuccess: async (report, file) => {
      await refreshRoster(queryClient, cohort.id);
      show(
        `Imported ${file.name} into ${cohort.name}: ${students(report.added, 'new')}, ${String(report.updated)} updated.`,
        'ok',
      );
      preview.reset();
      onImported();
    },
  });
  return { preview, save };
}

export function RosterImport({ cohort, route }: { cohort: CohortSummary; route: RosterRoute }) {
  const [file, setFile] = useState<ChosenFile | null>(null);
  const [inputKey, setInputKey] = useState(0);
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const { preview, save } = useRosterImport(cohort, route, () => {
    setFile(null);
    setInputKey((key) => key + 1);
  });
  const report = preview.data;
  const changes = report === undefined ? 0 : report.added + report.updated;
  const ready = report?.errors.length === 0 && changes > 0;

  async function choose(event: ChangeEvent<HTMLInputElement>) {
    const chosen = event.target.files?.item(0) ?? null;
    preview.reset();
    save.reset();
    setReadFailure(null);
    if (chosen === null) {
      setFile(null);
      return;
    }
    try {
      const next = { name: chosen.name, text: await readText(chosen) };
      setFile(next);
      preview.mutate(next);
    } catch (error) {
      setFile(null);
      preview.reset();
      save.reset();
      setReadFailure(error instanceof Error ? error.message : 'The file could not be read. Choose it again.');
    }
  }

  return (
    <Panel
      title="Import class list"
      actions={
        <a href={template} download="class-list-template.csv" className="text-sm font-medium text-action">
          Download CSV template
        </a>
      }
    >
      <div className="flex flex-col gap-4">
        <div className="grid items-start gap-x-4 gap-y-4 md:grid-cols-[minmax(0,1fr)_auto]">
          <div className="min-w-0">
            <Field
              label="Class list (CSV)"
              hint="The first row must be: roll_number, name, email."
              error={readFailure ?? preview.error?.message}
            >
              {(control) => (
                <input
                  key={inputKey}
                  {...control}
                  type="file"
                  className={fileInput}
                  accept=".csv,text/csv"
                  onChange={(event) => {
                    void choose(event);
                  }}
                />
              )}
            </Field>
          </div>
          <div className="md:pt-7.5">
            <Button
              variant="primary"
              disabled={!ready || file === null || save.isPending || preview.isPending}
              onClick={() => {
                if (file !== null) {
                  save.mutate(file);
                }
              }}
            >
              {save.isPending ? 'Importing' : preview.isPending ? 'Checking the file' : 'Import class list'}
            </Button>
          </div>
        </div>
        {report === undefined ? null : <RosterReportView report={report} />}
        {save.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {save.error.message}
          </p>
        )}
      </div>
    </Panel>
  );
}
