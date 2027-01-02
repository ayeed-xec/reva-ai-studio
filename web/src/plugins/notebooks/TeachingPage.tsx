import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';

export default function TeachingPage() {
  return (
    <>
      <PageHead
        title="Student notebooks"
        subtitle="Read the saved versions of a student's notebook. Only the student can restore one."
      />
      <EmptyState
        title="Choose the student in Grading"
        detail="Open an assignment, choose a student and press Versions."
        action={
          <ButtonLink variant="primary" to="/grading/review">
            Go to grading
          </ButtonLink>
        }
      />
    </>
  );
}
