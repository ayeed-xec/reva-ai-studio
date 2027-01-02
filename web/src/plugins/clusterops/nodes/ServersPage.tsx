import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { UpdatedAgo } from '../../../ui/UpdatedAgo';
import { EmptyState } from '../../../ui/states';
import { serversQuery, type ClusterServer } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';
import { GpuUseList, ServerState } from './ServerState';

function ServerRow({ server }: { server: ClusterServer }) {
  const path = `/clusterops/servers/${server.name}`;
  return (
    <Row
      title={server.name}
      note={
        <>
          {`${server.group === null ? 'No group' : `Group ${server.group}`}, ${String(server.programs)} ${server.programs === 1 ? 'program' : 'programs'}`}
          {server.warnings.length === 0 ? null : (
            <span className="block font-medium text-warn">{server.warnings.join(', ')}</span>
          )}
        </>
      }
      status={<ServerState server={server} />}
      facts={<GpuUseList server={server} />}
      actions={
        <ButtonLink size="sm" to={path} aria-label={`Open ${server.name}`}>
          Open
        </ButtonLink>
      }
    />
  );
}

function urgency(server: ClusterServer) {
  return !server.ready ? 0 : server.warnings.length > 0 ? 1 : 2;
}

export default function ServersPage() {
  const servers = useQuery(serversQuery);
  return (
    <>
      <PageHead
        title="Servers"
        actions={<UpdatedAgo at={servers.dataUpdatedAt} />}
        subtitle="Open a server to pause it or move its work off."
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
            <Rows label="Servers">
              {[...list]
                .sort((one, other) => urgency(one) - urgency(other))
                .map((server) => (
                <ServerRow key={server.name} server={server} />
              ))}
            </Rows>
          )
        }
      </QueryStatus>
    </>
  );
}
