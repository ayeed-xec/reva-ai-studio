import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import type { RosterReport } from './api';
import { students } from './describe';

function summary(report: RosterReport) {
  const rows = report.rows === 1 ? '1 row' : `${String(report.rows)} rows`;
  return `${rows} read: ${students(report.added, 'new')}, ${students(report.updated, 'with changed details')}, ${String(report.unchanged)} already enrolled as shown.`;
}

export function RosterReportView({ report }: { report: RosterReport }) {
  const changes = report.added + report.updated;
  return (
    <section aria-label="Check result" className="flex flex-col gap-3">
      <p className="text-sm text-text">{summary(report)}</p>
      {report.not_in_file === 0 ? null : (
        <p className="text-sm text-muted">
          {students(report.not_in_file)} enrolled in this batch {report.not_in_file === 1 ? 'is' : 'are'} not in this
          file; importing keeps them enrolled.
        </p>
      )}
      {report.errors.length === 0 ? (
        <p className="text-sm text-text">
          {changes === 0 ? (
            'Nothing to import: every student in this file is already enrolled as shown.'
          ) : (
            <>
              <Pill tone="ok">Ready</Pill> No errors. Import the class list to save these changes.
            </>
          )}
        </p>
      ) : (
        <>
          <p className="text-sm text-text">
            <Pill tone="err">{report.errors.length === 1 ? '1 row to fix' : `${String(report.errors.length)} rows to fix`}</Pill>{' '}
            Nothing can be imported until these rows are fixed in the file.
          </p>
          <Table
            caption="Rows with errors"
            rows={report.errors}
            rowKey={(error) => `${String(error.line)} ${error.message}`}
            columns={[
              { header: 'Line', cell: (error) => error.line, numeric: true },
              {
                header: 'Roll number',
                cell: (error) => <span className="font-mono">{error.roll_number ?? '—'}</span>,
              },
              { header: 'Problem', cell: (error) => error.message },
            ]}
          />
        </>
      )}
    </section>
  );
}
