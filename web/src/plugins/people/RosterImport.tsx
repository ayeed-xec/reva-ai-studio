import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import {
  cohortQuery,
  cohortsQuery,
  importRoster,
  previewRoster,
  taughtCohortQuery,
  taughtCohortsQuery,
  usersQuery,
  type CohortSummary,
  type RosterRoute,
} from './api';
import { students } from './describe';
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
      await Promise.all(
        [
          cohortQuery(cohort.id).queryKey,
          cohortsQuery.queryKey,
          taughtCohortQuery(cohort.id).queryKey,
          taughtCohortsQuery.queryKey,
          usersQuery.queryKey,
        ].map((queryKey) =>
          queryClient.invalidateQueries({ queryKey }),
        ),
      );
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
    <Panel title="Import class list">
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-60 flex-1">
            <Field
              label="Class list (CSV)"
              hint="Use a CSV with these column names in the first row: roll_number, name, email. Example: 21CS001, Asha Rao, asha@reva.edu.in."
              error={readFailure ?? preview.error?.message}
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
          <a href={template} download="class-list-template.csv" className="text-sm font-medium text-action">
            Download CSV template
          </a>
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
