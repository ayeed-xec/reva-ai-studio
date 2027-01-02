import { useState, type ReactNode } from 'react';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import type { Enrolment } from './api';
import { students } from './describe';
import { SearchBox } from './SearchBox';

const SEARCH_FROM = 9;

interface EnrolmentTableProps {
  batch: string;
  enrolments: readonly Enrolment[];
  emptyDetail: string;
  add?: ReactNode;
  removal?: (enrolment: Enrolment) => ReactNode;
}

export function EnrolmentTable({ batch, enrolments, emptyDetail, add, removal }: EnrolmentTableProps) {
  const [search, setSearch] = useState('');
  const wanted = search.trim().toLowerCase();
  const shown = enrolments.filter((enrolment) =>
    [enrolment.display_name, enrolment.email, enrolment.roll_number].some((text) => text.toLowerCase().includes(wanted)),
  );
  if (enrolments.length === 0) {
    return <EmptyState title="No students yet" detail={emptyDetail} action={add} />;
  }
  return (
    <Panel
      title={students(enrolments.length)}
      flush
      actions={
        <div className="flex flex-wrap items-center gap-3">
          {enrolments.length < SEARCH_FROM ? null : (
            <SearchBox label="Find a student in this batch" value={search} onChange={setSearch} />
          )}
          {add}
        </div>
      }
    >
      {shown.length === 0 ? <p className="px-6 text-sm text-muted">No student matches.</p> : null}
      {shown.length === 0 ? null : <Table
        caption={`Students in ${batch}`}
        rows={shown}
        rowKey={(enrolment) => enrolment.roll_number}
        columns={[
          {
            header: 'Student',
            cell: (enrolment) => (
              <span className="grid min-w-0">
                <span className="font-medium text-ink">{enrolment.display_name}</span>
                <span className="break-all text-muted">{enrolment.email}</span>
              </span>
            ),
          },
          { header: 'Roll number', cell: (enrolment) => <span className="font-mono">{enrolment.roll_number}</span> },
          ...(removal === undefined ? [] : [{ header: 'Change', cell: removal }]),
        ]}
      />}
    </Panel>
  );
}
