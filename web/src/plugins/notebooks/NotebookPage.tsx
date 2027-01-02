import { useQuery } from '@tanstack/react-query';
import { lazy, Suspense, useMemo } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { LoadingState } from '../../ui/states';
import { labFileQuery, notebookQuery, type NotebookPage as Notebook } from './api';
import { readStory } from './story/readStory';

const NotebookWorkspace = lazy(() => import('./NotebookWorkspace'));
const StoryPlayer = lazy(() => import('./story/StoryPlayer'));

export default function NotebookPage() {
  const { labId = '' } = useParams();
  const page = useQuery(notebookQuery(labId));
  return (
    <QueryStatus query={page} loading="Opening your lab" failure="Your lab could not be opened">
      {(notebook) => <LabDoor key={labId} lab={labId} notebook={notebook} />}
    </QueryStatus>
  );
}

function LabDoor({ lab, notebook }: { lab: string; notebook: Notebook }) {
  const inBrowser = notebook.runs_in === 'browser' && notebook.browser_ready;
  const file = useQuery(labFileQuery(lab, inBrowser ? notebook.notebook_file : null));
  const story = useMemo(() => readStory(file.data), [file.data]);
  const opening = <LoadingState label="Opening your lab" />;
  if (file.isLoading) {
    return opening;
  }
  return (
    <Suspense fallback={opening}>
      {story === null ? (
        <NotebookWorkspace lab={lab} notebook={notebook} />
      ) : (
        <StoryPlayer lab={lab} notebook={notebook} story={story} />
      )}
    </Suspense>
  );
}
