import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { LabCover } from '../../ui/LabCover';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { myNotebooksQuery, type MyNotebook } from './api';
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

const moment = new Intl.DateTimeFormat('en-IN', {
  timeZone: STUDIO_TIME_ZONE,
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

function versionCount(count: number) {
  return count === 1 ? '1 version' : `${String(count)} versions`;
}

function NotebookCard({ notebook, first }: { notebook: MyNotebook; first: boolean }) {
  const closed = notebook.lab_title === null;
  const title = notebook.lab_title ?? 'A lab that is closed now';
  return (
    <li className={first ? 'grid items-center gap-x-10 gap-y-6 sm:col-span-full lg:grid-cols-[1.25fr_1fr]' : 'flex flex-col gap-3.5'}>
      <div className={`overflow-hidden ${first ? 'aspect-[16/8] rounded-panel' : 'aspect-[16/9] rounded-lg'} ${closed ? 'opacity-50' : ''}`}>
        <LabCover lab={notebook.lab_id} title={title} />
      </div>
      <div className={`flex flex-col items-start ${first ? 'gap-6' : 'gap-3'}`}>
        <div className="flex flex-col gap-1">
          {first ? <p className="text-sm text-muted">Carry on where you stopped</p> : null}
          <h2 className={first ? 'text-2xl font-medium tracking-[-0.035em] text-ink' : 'text-md font-medium tracking-tight text-ink'}>
            {title}
          </h2>
          <p className="text-sm text-muted">
            Saved {moment.format(new Date(notebook.saved_at))} · <span>{versionCount(notebook.versions)}</span>
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          {closed ? null : (
            <ButtonLink variant={first ? 'primary' : 'secondary'} to={`/notebooks/${notebook.lab_id}`} aria-label={`Open ${title}`}>
              Open
            </ButtonLink>
          )}
          {notebook.previous_version === null ? null : (
            <ButtonLink
              variant="ghost"
              to={`/notebooks/${notebook.lab_id}/compare?older=${notebook.previous_version}&newer=${notebook.latest_version}`}
              aria-label={`Compare the last two saves of ${closed ? 'this lab' : title}`}
            >
              Compare last two saves
            </ButtonLink>
          )}
        </div>
      </div>
    </li>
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
    <>
      <PageHead title="My notebooks" subtitle="Your own copy of every lab you have started." />
      <QueryStatus query={notebooks} loading="Loading your notebooks" failure="Your notebooks could not be loaded">
        {({ notebooks: list }) =>
          list.length === 0 ? (
            <NoNotebooks />
          ) : (
            <ul aria-label="Your notebooks" className="grid gap-x-6 gap-y-12 sm:grid-cols-2 xl:grid-cols-3">
              {[...list]
                .sort((one, other) => Date.parse(other.saved_at) - Date.parse(one.saved_at))
                .map((notebook, place) => (
                  <NotebookCard key={notebook.lab_id} notebook={notebook} first={place === 0 && notebook.lab_title !== null} />
                ))}
            </ul>
          )
        }
      </QueryStatus>
    </>
  );
}
