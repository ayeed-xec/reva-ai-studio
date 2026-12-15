import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { PageHead } from "../../ui/PageHead";
import { Pill, type PillTone } from "../../ui/Pill";
import { Table } from "../../ui/Table";
import { EmptyState } from "../../ui/states";
import { TopicName } from "./topics";
import {
  deliveriesQuery,
  type DeliveryState,
  type NotificationDelivery,
} from "./api";
import { formatDateTime } from "../../ui/formatDate";

const states: Record<DeliveryState, { label: string; tone: PillTone }> = {
  queued: { label: "Queued", tone: "info" },
  retrying: { label: "Retrying", tone: "warn" },
  delivered: { label: "Delivered", tone: "ok" },
  failed: { label: "Failed", tone: "err" },
};

function detail(delivery: NotificationDelivery) {
  if (delivery.last_error !== null) {
    return delivery.last_error;
  }
  if (
    delivery.state === "queued" &&
    new Date(delivery.deliver_after).getTime() > Date.now()
  ) {
    return `Held for quiet hours until ${formatDateTime(delivery.deliver_after)}`;
  }
  return delivery.subject ?? "—";
}

function destination(delivery: NotificationDelivery) {
  if (delivery.address === null) {
    return "No address on record";
  }
  return delivery.channel === "teams"
    ? `Teams: ${delivery.address}`
    : delivery.address;
}

export default function DeliveriesPage() {
  const deliveries = useQuery(deliveriesQuery);
  return (
    <>
      <PageHead
        title="Sent notifications"
        subtitle="The 200 most recent notifications, newest first. A delivery that fails because a mail server or Teams is down is retried with growing waits for about 50 minutes."
      />
      <QueryStatus
        query={deliveries}
        loading="Loading the notification log"
        failure="The notification log could not be loaded"
      >
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No notifications have been sent yet"
              detail="Each notification a plugin asks for appears here with where it went and whether it arrived."
            />
          ) : (
            <Table
              caption="Sent notifications"
              rows={list}
              rowKey={(delivery) => delivery.id}
              columns={[
                {
                  header: "Requested",
                  cell: (delivery) => formatDateTime(delivery.created_at),
                },
                {
                  header: "To",
                  cell: (delivery) => (
                    <div className="flex flex-col">
                      <span>{delivery.recipient_name}</span>
                      <span className="text-xs text-muted">
                        {destination(delivery)}
                      </span>
                    </div>
                  ),
                },
                {
                  header: "Message",
                  cell: (delivery) => <TopicName topic={delivery.topic} />,
                },
                {
                  header: "State",
                  cell: (delivery) => (
                    <Pill tone={states[delivery.state].tone}>
                      {states[delivery.state].label}
                    </Pill>
                  ),
                },
                {
                  header: "Attempts",
                  numeric: true,
                  cell: (delivery) => delivery.attempts,
                },
                { header: "Detail", cell: detail },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
