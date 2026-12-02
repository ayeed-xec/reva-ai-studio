import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { PageHead } from '../../../ui/PageHead';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { spacesQuery, type ClusterSpace } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';

const columns = [
  { header: 'Space', cell: (space: ClusterSpace) => space.name },
  {
    header: 'Looked after by the studio',
    cell: (space: ClusterSpace) => (space.watched ? <Pill tone="info">Yes</Pill> : 'No'),
  },
  { header: 'Programs', cell: (space: ClusterSpace) => String(space.programs), numeric: true },
  {
    header: 'In trouble',
    cell: (space: ClusterSpace) =>
      space.in_trouble === 0 ? 'None' : <Pill tone="err">{`${String(space.in_trouble)} in trouble`}</Pill>,
  },
  { header: 'GPUs in use', cell: (space: ClusterSpace) => String(space.gpus_in_use), numeric: true },
];

export default function SpacesPage() {
  const spaces = useQuery(spacesQuery);
  return (
    <>
      <PageHead
        title="Spaces"
        subtitle="The cluster keeps each part of the studio in its own space, such as inference or fine-tuning. Programs in trouble are listed on Fix a problem."
      />
      <ConsoleLinks />
      <QueryStatus query={spaces} loading="Loading the spaces" failure="The spaces could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="The cluster lists no spaces"
              detail="Check that the studio's access key may list spaces; ask the cluster administrator if not."
            />
          ) : (
            <Table caption="Spaces" columns={columns} rows={list} rowKey={(space) => space.name} />
          )
        }
      </QueryStatus>
    </>
  );
}
