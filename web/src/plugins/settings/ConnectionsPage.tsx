import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import {
  connectionsQuery,
  restartStudio,
  type ConnectionCard as Card,
} from "./api";
import { ConnectionCard } from "./ConnectionCard";
import { LangfuseCard } from "./LangfuseCard";

function RestartPanel() {
  const [asked, setAsked] = useState(false);
  const restart = useMutation({ mutationFn: restartStudio });
  if (restart.isSuccess) {
    return (
      <p role="status" className="text-sm font-medium text-text">
        The studio is restarting. Reload this page in a minute to see the new
        connections in use.
      </p>
    );
  }
  return (
    <Panel title="Saved changes wait for a restart">
      <div className="flex flex-col gap-3 text-sm text-text">
        <p>
          The studio reads connections when it starts. Restarting signs nobody
          out, but pages and chats in progress stop for about a minute.
        </p>
        <div className="flex flex-wrap gap-2">
          {asked ? (
            <>
              <Button
                variant="primary"
                disabled={restart.isPending}
                onClick={() => {
                  restart.mutate();
                }}
              >
                {restart.isPending ? "Restarting" : "Restart now"}
              </Button>
              <Button
                onClick={() => {
                  setAsked(false);
                }}
              >
                Not now
              </Button>
            </>
          ) : (
            <Button
              onClick={() => {
                setAsked(true);
              }}
            >
              Restart the studio
            </Button>
          )}
        </div>
        {restart.error === null ? null : (
          <p role="alert" className="font-medium text-err">
            {restart.error.message}
          </p>
        )}
      </div>
    </Panel>
  );
}

function Cards({ cards }: { cards: readonly Card[] }) {
  return (
    <div className="flex flex-col gap-4">
      {cards.some((card) => card.waiting_for_restart) ? <RestartPanel /> : null}
      <div className="grid gap-4 lg:grid-cols-2">
        {cards.map((card) => (
          <ConnectionCard
            key={`${card.connection} ${card.saved?.saved_at ?? "file"}`}
            card={card}
          />
        ))}
      </div>
    </div>
  );
}

export default function ConnectionsPage() {
  const cards = useQuery(connectionsQuery);
  return (
    <>
      <PageHead
        title="Connections"
        subtitle="Where the studio finds the cluster, the class model router and the monitoring services. A value saved here wins over studio.toml."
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
