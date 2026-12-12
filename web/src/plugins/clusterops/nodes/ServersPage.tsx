import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { PageHead } from '../../../ui/PageHead';
import { UpdatedAgo } from '../../../ui/UpdatedAgo';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { serversQuery, type ClusterServer } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { GpuUseList, ServerState } from './ServerState';

const columns = [
  {
    header: 'Server',
    cell: (server: ClusterServer) => <Link to={`/clusterops/servers/${server.name}`}>{server.name}</Link>,
  },
  { header: 'Group', cell: (server: ClusterServer) => server.group ?? 'No group' },
  { header: 'State', cell: (server: ClusterServer) => <ServerState server={server} /> },
  { header: 'GPUs in use', cell: (server: ClusterServer) => <GpuUseList server={server} /> },
  { header: 'Programs', cell: (server: ClusterServer) => String(server.programs), numeric: true },
  {
    header: 'Warnings',
    cell: (server: ClusterServer) =>
      server.warnings.length === 0 ? 'None' : <Pill tone="warn">{server.warnings.join(', ')}</Pill>,
  },
];

export default function ServersPage() {
  const servers = useQuery(serversQuery);
  return (
    <>
      <PageHead
        title="Servers and GPUs"
        actions={<UpdatedAgo at={servers.dataUpdatedAt} />}
        subtitle="Each server in the cluster, its group, its GPUs and what runs on it. Open a server to pause it or move its work off."
      />
      <ConsoleLinks />
      <QueryStatus query={servers} loading="Loading the servers" failure="The servers could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="The cluster lists no servers"
              detail="Check that the cluster address and access key in the studio settings point at the right cluster."
            />
          ) : (
            <Table caption="Servers" columns={columns} rows={list} rowKey={(server) => server.name} />
          )
        }
      </QueryStatus>
    </>
  );
}
