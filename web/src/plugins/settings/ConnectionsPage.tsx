import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { PageHead } from "../../ui/PageHead";
import { connectionsQuery, type ConnectionCard as Card } from "./api";
import { ConnectionCard } from "./ConnectionCard";
import { LangfuseCard } from "./LangfuseCard";

function Cards({ cards }: { cards: readonly Card[] }) {
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      {cards.map((card) => (
        <ConnectionCard
          key={`${card.connection} ${card.saved?.saved_at ?? "file"}`}
          card={card}
        />
      ))}
    </div>
  );
}

export default function ConnectionsPage() {
  const cards = useQuery(connectionsQuery);
  return (
    <>
      <PageHead
        title="Connections"
        subtitle="Where the studio finds the cluster, the class model router and the monitoring services. A value saved here wins over the server configuration file (ask IT to change it) and is in use as soon as it is saved."
      />
      <QueryStatus
        query={cards}
        loading="Loading the connections"
        failure="The connections could not be loaded"
      >
        {(loaded) => <Cards cards={loaded} />}
      </QueryStatus>
      <LangfuseCard />
    </>
  );
}
