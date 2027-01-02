import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ConfirmButton } from '../../ui/Dialog';
import { useToasts } from '../../ui/toasts';
import { removeStudent, type Enrolment, type RosterRoute } from './api';
import { refreshRoster } from './refreshRoster';

interface RemoveStudentProps {
  cohort: string;
  batch: string;
  student: Enrolment;
  route: RosterRoute;
}

export function RemoveStudent({ cohort, batch, student, route }: RemoveStudentProps) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const remove = useMutation({
    mutationFn: () => removeStudent(cohort, student.roll_number, route),
    onSuccess: async () => {
      show(`${student.display_name} is no longer in ${batch}.`, 'ok');
      await refreshRoster(client, cohort);
    },
  });
  return (
    <span className="grid justify-items-end gap-1">
      <ConfirmButton
        size="sm"
        variant="ghost"
        danger
        disabled={remove.isPending}
        aria-label={`Remove ${student.display_name} from ${batch}`}
        title={`Remove ${student.display_name}?`}
        detail={`They can no longer open the labs of ${batch}. Their notebooks, submissions and marks are kept. Add them again to give access back.`}
        confirm="Remove"
        onConfirm={() => {
          remove.mutate();
        }}
      >
        Remove
      </ConfirmButton>
      {remove.error === null ? null : (
        <span role="alert" className="text-xs font-medium text-err">
          {remove.error.message}
        </span>
      )}
    </span>
  );
}
