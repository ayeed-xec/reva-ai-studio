import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { myLabsQuery } from './api';
import { teamSummary } from './labels';
import { ClassSlotsPanel } from './ClassSlotsPanel';
import { NewLabForm } from './NewLabForm';
import { NoBatchState, useHasNoBatch } from '../../shell/NoBatch';

function focusNewLab() {
  document.querySelector<HTMLInputElement>('form[aria-label="New lab"] input')?.focus();
}

function MyLabs() {
  const labs = useQuery(myLabsQuery);
  const [leadless, setLeadless] = useState(false);
  return (
    <Panel title="Your labs" flush>
      <div className="flex flex-col gap-3 p-4">
        <QueryStatus query={labs} loading="Loading your labs" failure="Your labs could not be loaded">
          {(list) => {
            if (list.length === 0) {
              return (
                <EmptyState
                  title="No labs yet"
                  detail="Create your first lab below: give it a code and a title, then add its notebook and checks."
                  action={
                    <Button variant="primary" onClick={focusNewLab}>
                      Create a lab
                    </Button>
                  }
                />
              );
            }
            const withoutLead = list.filter((lab) => teamSummary(lab.team) === null);
            const shown = leadless ? withoutLead : list;
            return (
              <>
                {withoutLead.length === 0 ? null : (
                  <label className="flex items-center gap-2 text-sm text-text">
                    <input
                      type="checkbox"
                      checked={leadless}
                      onChange={(event) => {
                        setLeadless(event.target.checked);
                      }}
                    />
                    {`Show only labs with no lead (${String(withoutLead.length)})`}
                  </label>
                )}
                <Table
                  caption="Your labs"
                  rows={shown}
                  rowKey={(lab) => lab.id}
                  columns={[
                    {
                      header: 'Lab',
                      cell: (lab) => (
                        <Link to={`/teaching/labs/${lab.id}`} className="font-semibold text-action">
                          {lab.title}
                          <span className="ml-2 font-normal text-muted">{lab.slug}</span>
                        </Link>
                      ),
                    },
                    {
                      header: 'Lead',
                      cell: (lab) => teamSummary(lab.team) ?? <Pill tone="warn">No lead</Pill>,
                    },
                    {
                      header: 'Status',
                      cell: (lab) =>
                        lab.latest_published ? (
                          <Pill tone="ok">{`Version ${String(lab.latest_version)} published`}</Pill>
                        ) : (
                          <Pill tone="info">{`Version ${String(lab.latest_version)} draft`}</Pill>
                        ),
                    },
                    {
                      header: 'Submitted',
                      cell: (lab) =>
                        lab.batches.length === 0 ? (
                          <span className="text-muted">Not published yet</span>
                        ) : (
                          <ul className="flex flex-col gap-0.5">
                            {lab.batches.map((batch) => (
                              <li key={batch.id}>
                                {`${batch.name}: ${String(batch.submitted)} of ${String(batch.enrolled)} submitted`}
                              </li>
                            ))}
                          </ul>
                        ),
                    },
                  ]}
                />
              </>
            );
          }}
        </QueryStatus>
      </div>
    </Panel>
  );
}

export default function LabBuilderPage() {
  const noBatch = useHasNoBatch();
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Build and publish labs"
        subtitle="Create a lab, add its teaching team and publish it to a batch. Published versions never change."
      />
      {noBatch ? <NoBatchState /> : null}
      <MyLabs />
      <NewLabForm />
      <ClassSlotsPanel />
    </div>
  );
}
