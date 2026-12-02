import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { cohortQuery, cohortsQuery, importRoster, previewRoster, usersQuery, type CohortSummary } from './api';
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

function useRosterImport(cohort: CohortSummary, onImported: () => void) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const preview = useMutation({
    mutationFn: (file: ChosenFile) => previewRoster(cohort.id, file.text),
  });
  const save = useMutation({
    mutationFn: (file: ChosenFile) => importRoster(cohort.id, file.text),
    onSuccess: async (report, file) => {
      await Promise.all(
        [cohortQuery(cohort.id).queryKey, cohortsQuery.queryKey, usersQuery.queryKey].map((queryKey) =>
          queryClient.invalidateQueries({ queryKey }),
        ),
      );
      show(
        `Imported ${file.name} into ${cohort.name}: ${String(report.added)} added, ${String(report.updated)} updated.`,
        'ok',
      );
      preview.reset();
      onImported();
    },
  });
  return { preview, save };
}

export function RosterImport({ cohort }: { cohort: CohortSummary }) {
  const [file, setFile] = useState<ChosenFile | null>(null);
  const [inputKey, setInputKey] = useState(0);
  const { preview, save } = useRosterImport(cohort, () => {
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
    setFile(chosen === null ? null : { name: chosen.name, text: await readText(chosen) });
  }

  return (
    <Panel title="Import class list">
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-60 flex-1">
            <Field
              label="Class list (CSV)"
              hint="The first row names the columns roll_number, name and email. Other columns are ignored."
              error={preview.error?.message}
            >
              {(control) => (
                <TextInput
                  key={inputKey}
                  {...control}
                  type="file"
                  accept=".csv,text/csv"
                  onChange={(event) => {
                    void choose(event);
                  }}
                />
              )}
            </Field>
          </div>
          <Button
            disabled={file === null || preview.isPending}
            onClick={() => {
              if (file !== null) {
                preview.mutate(file);
              }
            }}
          >
            {preview.isPending ? 'Checking' : 'Check file'}
          </Button>
          <Button
            variant="primary"
            disabled={!ready || file === null || save.isPending}
            onClick={() => {
              if (file !== null) {
                save.mutate(file);
              }
            }}
          >
            {save.isPending ? 'Importing' : 'Import class list'}
          </Button>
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
