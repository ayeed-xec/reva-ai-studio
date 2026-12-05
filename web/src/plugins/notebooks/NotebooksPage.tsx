import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';

export default function NotebooksPage() {
  return (
    <div className="flex flex-col gap-4">
      <PageHead title="My notebooks" subtitle="Each lab opens in its own notebook." />
      <EmptyState
        title="Open a lab to start its notebook"
        detail="Each lab has its own notebook. Find the lab you are working on in your lab list and open it from there."
        action={
          <ButtonLink variant="primary" to="/labs">
            Go to my labs
          </ButtonLink>
        }
      />
    </div>
  );
}
