import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Field, Select, TextInput } from "../../ui/Field";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { EmptyState } from "../../ui/states";
import {
  type InsightsReportOptions,
  reportAddress,
  reportOptionsQuery,
  setReportMail,
  weekSpan,
} from "./api";

const download =
  "inline-flex h-8 items-center justify-center gap-1.5 whitespace-nowrap rounded-box border px-3 text-sm font-medium no-underline border-line-strong bg-bg text-ink hover:bg-hover";

function ReportForm({ options }: { options: InsightsReportOptions }) {
  const client = useQueryClient();
  const [week, setWeek] = useState(options.week);
  const [batch, setBatch] = useState("");
  const mail = useMutation({
    mutationFn: setReportMail,
    onSuccess: (_, subscribed) => {
      client.setQueryData(reportOptionsQuery.queryKey, {
        ...options,
        subscribed,
      });
    },
  });
  if (!options.whole_studio && options.batches.length === 0) {
    return (
      <EmptyState
        title="You do not mentor any batch yet"
        detail="The weekly report covers the batches you mentor. Ask an administrator to add you to a batch."
      />
    );
  }
  const scopes = [
    {
      value: "",
      label: options.whole_studio ? "The whole studio" : "All my batches",
    },
    ...options.batches.map((choice) => ({
      value: choice.id,
      label: choice.name,
    })),
  ];
  return (
    <Panel title={`Week of ${weekSpan(week)}`}>
      <div className="flex flex-col gap-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Week starting">
            {(control) => (
              <TextInput
                {...control}
                type="date"
                value={week}
                onChange={(event) => {
                  setWeek(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Batch">
            {(control) => (
              <Select
                {...control}
                options={scopes}
                value={batch}
                onChange={(event) => {
                  setBatch(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <p className="text-sm text-muted">
          Attendance, lab completion, grades, GPU minutes and AI use for each
          person, one sheet each.
        </p>
        <div className="flex flex-wrap gap-2">
          <a
            className={download}
            href={reportAddress("xlsx", week, batch)}
            download
          >
            Download Excel
          </a>
          <a
            className={download}
            href={reportAddress("pdf", week, batch)}
            download
          >
            Download PDF
          </a>
        </div>
        <label className="flex items-center gap-2 text-sm text-text">
          <input
            type="checkbox"
            className="size-4 accent-action"
            checked={options.subscribed}
            disabled={mail.isPending}
            onChange={(event) => {
              mail.mutate(event.target.checked);
            }}
          />
          Email me the weekly report
        </label>
        {mail.isError ? (
          <p className="text-sm text-err">
            Your choice could not be saved. Try again.
          </p>
        ) : null}
      </div>
    </Panel>
  );
}

export default function WeeklyReportPage() {
  const options = useQuery(reportOptionsQuery);
  return (
    <>
      <PageHead
        title="Weekly report"
        subtitle="Download last week's report as Excel or PDF, or have it emailed to you every Monday."
      />
      <QueryStatus
        query={options}
        loading="Loading the report options"
        failure="The report options could not be loaded"
      >
        {(loaded) => <ReportForm options={loaded} />}
      </QueryStatus>
    </>
  );
}
