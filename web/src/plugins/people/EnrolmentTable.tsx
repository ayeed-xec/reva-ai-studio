import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import type { Enrolment } from './api';
import { students } from './describe';

interface EnrolmentTableProps {
  batch: string;
  enrolments: readonly Enrolment[];
  emptyDetail: string;
}

export function EnrolmentTable({ batch, enrolments, emptyDetail }: EnrolmentTableProps) {
  if (enrolments.length === 0) {
    return <EmptyState title="No students yet" detail={emptyDetail} />;
  }
  return (
    <Panel title={students(enrolments.length)} flush>
      <Table
        caption={`Students in ${batch}`}
        rows={enrolments}
        rowKey={(enrolment) => enrolment.roll_number}
        columns={[
          { header: 'Roll number', cell: (enrolment) => <span className="font-mono">{enrolment.roll_number}</span> },
          { header: 'Name', cell: (enrolment) => enrolment.display_name },
          { header: 'Email', cell: (enrolment) => enrolment.email },
        ]}
      />
    </Panel>
  );
}
