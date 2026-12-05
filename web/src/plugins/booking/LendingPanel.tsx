import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { Table } from '../../ui/Table';
import type { BookingPool, LendingSwitches, Loan } from './api';
import { clockTime, poolNames } from './format';

interface Direction {
  lender: BookingPool;
  enabled: boolean;
  label: string;
  offer: string;
}

function directions(lending: LendingSwitches): readonly Direction[] {
  return [
    {
      lender: 'researcher',
      enabled: lending.researcher_lends,
      label: 'Students can borrow idle research GPUs',
      offer: 'Let students borrow idle research GPUs',
    },
    {
      lender: 'student',
      enabled: lending.student_lends,
      label: 'Researchers can borrow idle student GPUs',
      offer: 'Let researchers borrow idle student GPUs',
    },
  ];
}

function reclaim(loan: Loan): string {
  if (loan.notice_at === null || loan.stops_at === null) {
    return 'None';
  }
  return `Told at ${clockTime(loan.notice_at)}, stops ${clockTime(loan.stops_at)}`;
}

function sentenceCase(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
}

interface LendingPanelProps {
  lending: LendingSwitches;
  loans: readonly Loan[];
  busy: boolean;
  onSwitch: (lender: BookingPool, enabled: boolean) => void;
}

export function LendingPanel({ lending, loans, busy, onSwitch }: LendingPanelProps) {
  const off = directions(lending).find((direction) => !direction.enabled);
  return (
    <Panel title="Borrowing between pools" flush>
      <ul className="flex flex-col divide-y divide-line border-b border-line">
        {directions(lending).map((direction) => (
          <li key={direction.lender} className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
            <span className="text-sm text-ink">{direction.label}</span>
            <span className="flex items-center gap-2">
              <Pill tone={direction.enabled ? 'ok' : 'neutral'}>{`Lending: ${direction.enabled ? 'on' : 'off'}`}</Pill>
              <ConfirmButton
                aria-label={`${direction.enabled ? 'Turn off' : 'Turn on'}: ${direction.label}`}
                disabled={busy}
                title={`${direction.enabled ? 'Turn off' : 'Turn on'} lending?`}
                detail={
                  direction.enabled
                    ? `${direction.label} stops. Loans already running finish their slot.`
                    : `${direction.label}: when one pool has no free GPU, it can use an idle GPU from the other pool. The lending pool gets it back with notice when it needs it.`
                }
                confirm={direction.enabled ? 'Turn off' : 'Turn on'}
                onConfirm={() => {
                  onSwitch(direction.lender, !direction.enabled);
                }}
              >
                {direction.enabled ? 'Turn off' : 'Turn on'}
              </ConfirmButton>
            </span>
          </li>
        ))}
      </ul>
      {loans.length === 0 ? (
        <div className="p-4">
          <EmptyState
            title="No GPU has been lent yet"
            detail="When one pool has no free GPU and lending is on, it can use an idle GPU from the other pool. Each loan is listed here."
            action={
              off === undefined ? undefined : (
                <Button
                  variant="primary"
                  disabled={busy}
                  onClick={() => {
                    onSwitch(off.lender, true);
                  }}
                >
                  {off.offer}
                </Button>
              )
            }
          />
        </div>
      ) : (
        <Table
          caption="GPU loans"
          rows={loans}
          rowKey={(loan) => loan.booking_id}
          columns={[
            { header: 'Who', cell: (loan) => loan.borrower_name },
            { header: 'GPU', cell: (loan) => loan.slice_id },
            { header: 'Borrowed from', cell: (loan) => sentenceCase(poolNames[loan.lender_pool]) },
            { header: 'Starts', cell: (loan) => clockTime(loan.starts_at) },
            { header: 'Reclaim notice', cell: reclaim },
            { header: 'Ended', cell: (loan) => (loan.ended_at === null ? 'Not yet' : clockTime(loan.ended_at)) },
          ]}
        />
      )}
    </Panel>
  );
}
