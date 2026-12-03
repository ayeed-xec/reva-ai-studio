import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';

export default function TeachingPage() {
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Student notebooks"
        subtitle="See the saved versions of the notebooks of students in batches you teach."
      />
      <EmptyState
        title="Open a student's versions from Grading"
        detail="In Grading, open an assignment and press Versions next to a student. You can open each version to read it; only the student can restore one."
        action={
          <ButtonLink variant="primary" to="/grading/review">
            Go to grading
          </ButtonLink>
        }
      />
    </div>
  );
}
