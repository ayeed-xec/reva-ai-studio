import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { myNotebooksQuery, type MyNotebook } from './api';

const moment = new Intl.DateTimeFormat('en-IN', {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});

function versionCount(count: number) {
  return count === 1 ? '1 version' : `${String(count)} versions`;
}

function Actions({ notebook }: { notebook: MyNotebook }) {
  const title = notebook.lab_title ?? 'this lab';
  return (
    <div className="flex flex-wrap gap-2">
      {notebook.lab_title === null ? null : (
        <ButtonLink variant="primary" to={`/notebooks/${notebook.lab_id}`} aria-label={`Open ${title}`}>
          Open
        </ButtonLink>
      )}
      {notebook.previous_version === null ? null : (
        <ButtonLink
          to={`/notebooks/${notebook.lab_id}/compare?older=${notebook.previous_version}&newer=${notebook.latest_version}`}
          aria-label={`Compare the last two saves of ${title}`}
        >
          Compare
        </ButtonLink>
      )}
    </div>
  );
}

function NoNotebooks() {
  return (
    <EmptyState
      title="Open a lab to start its notebook"
      detail="Each lab has its own notebook. It shows up here once you save a version of it."
      action={
        <ButtonLink variant="primary" to="/labs">
          Go to my labs
        </ButtonLink>
      }
    />
  );
}

export default function NotebooksPage() {
  const notebooks = useQuery(myNotebooksQuery);
  return (
    <div className="flex flex-col gap-4">
      <PageHead title="My notebooks" subtitle="Each lab opens in its own notebook. Open one to carry on, or compare your last two saves." />
      <QueryStatus query={notebooks} loading="Loading your notebooks" failure="Your notebooks could not be loaded">
        {({ notebooks: list }) =>
          list.length === 0 ? (
            <NoNotebooks />
          ) : (
            <Table
              caption="Your notebooks"
              rows={list}
              rowKey={(notebook) => notebook.lab_id}
              columns={[
                { header: 'Lab', cell: (notebook) => notebook.lab_title ?? 'A lab that is closed now' },
                { header: 'Last saved', cell: (notebook) => moment.format(new Date(notebook.saved_at)) },
                { header: 'Versions', cell: (notebook) => versionCount(notebook.versions), numeric: true },
                { header: 'Actions', cell: (notebook) => <Actions notebook={notebook} /> },
              ]}
            />
          )
        }
      </QueryStatus>
    </div>
  );
}
