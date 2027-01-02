import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { PageHead } from '../../ui/PageHead';
import { Segmented } from '../../ui/Segmented';
import { BookedLabs } from './BookedLabs';
import { LabBooking } from './LabBooking';
import { TermBooking } from './TermBooking';
import { publishedLabsQuery, teachingCohortsQuery } from './api';

type Mode = 'one' | 'term';

const modes: readonly { value: Mode; label: string }[] = [
  { value: 'one', label: 'One lab' },
  { value: 'term', label: 'Semester' },
];

export default function BookingPage() {
  const cohorts = useQuery(teachingCohortsQuery);
  const labs = useQuery(publishedLabsQuery);
  const [mode, setMode] = useState<Mode>('one');
  const failure = cohorts.error ?? labs.error;
  const choices = { cohorts: cohorts.data ?? [], labs: labs.data ?? [] };
  return (
    <>
      <PageHead
        title="Timetable and booking"
        subtitle={
          mode === 'one'
            ? 'Book one lab. Preview the plan before you confirm.'
            : 'Book a different lab each week, at the same day and time.'
        }
        actions={<Segmented label="What to book" options={modes} value={mode} onChange={setMode} />}
      />
      {failure === null ? null : (
        <p role="alert" className="rounded-box bg-err-bg px-4 py-3 text-sm text-err">
          {`Your batches or labs could not be loaded. ${failure.message}`}
        </p>
      )}
      {mode === 'one' ? <LabBooking {...choices} /> : <TermBooking {...choices} />}
      <BookedLabs cohorts={choices.cohorts} />
    </>
  );
}
