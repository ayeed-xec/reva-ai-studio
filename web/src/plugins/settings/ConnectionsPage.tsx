import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import {
  connectionsQuery,
  langfuseQuery,
  type ConnectionCard as Card,
  type ConnectionName,
} from "./api";
import { ConnectionCard } from "./ConnectionCard";
import { LangfuseCard } from "./LangfuseCard";
import { useConnectionChecks, type CheckedName } from "./useConnectionChecks";

const monitoring: readonly ConnectionName[] = ["prometheus", "alertmanager"];

export default function ConnectionsPage() {
  const cards = useQuery(connectionsQuery);
  const langfuse = useQuery(langfuseQuery);
  const checks = useConnectionChecks();
  const monitors = (cards.data ?? []).filter((card) =>
    monitoring.includes(card.connection),
  );
  const ready: CheckedName[] = (cards.data ?? [])
    .filter((card) => card.address_from !== "missing")
    .map((card) => card.connection);
  if (langfuse.data !== undefined && langfuse.data.from !== "missing") {
    ready.push("langfuse");
  }

  function rows(list: readonly Card[]) {
    return list.map((card) => (
      <ConnectionCard
        key={card.connection}
        card={card}
        check={checks.of(card.connection)}
        onCheck={() => {
          void checks.check(card.connection);
        }}
        onSaved={() => {
          checks.forget(card.connection);
        }}
      />
    ));
  }

  return (
    <>
      <PageHead
        title="Connections"
        subtitle="The services the studio uses. A value saved here is used at once and replaces the one in the server configuration file."
        actions={
          ready.length === 0 ? undefined : (
            <Button
              busy={checks.busy}
              onClick={() => {
                for (const name of ready) {
                  void checks.check(name);
                }
              }}
            >
              Check all
            </Button>
          )
        }
      />
      <QueryStatus
        query={cards}
        loading="Loading the connections"
        failure="The connections could not be loaded"
      >
        {(loaded) => (
          <Panel title="Cluster and models" flush>
            <ul className="divide-y divide-line">
              {rows(
                loaded.filter((card) => !monitoring.includes(card.connection)),
              )}
            </ul>
          </Panel>
        )}
      </QueryStatus>
      <Panel title="Monitoring" flush>
        <ul className="divide-y divide-line">
          {rows(monitors)}
          <LangfuseCard
            check={checks.of("langfuse")}
            onCheck={() => {
              void checks.check("langfuse");
            }}
            onSaved={() => {
              checks.forget("langfuse");
            }}
          />
        </ul>
      </Panel>
    </>
  );
}
