import type { NotebookPanelProps } from './plugin';
import { useWorkspace } from './workspace';

export function DatasetsPanels() {
  const { panels } = useWorkspace();
  return (
    <>
      {panels.datasets.map((Panel, index) => (
        <Panel key={index} />
      ))}
    </>
  );
}

export function NotebookPanels(props: NotebookPanelProps) {
  const { panels } = useWorkspace();
  return (
    <>
      {panels.notebook.map((Panel, index) => (
        <Panel key={index} {...props} />
      ))}
    </>
  );
}
