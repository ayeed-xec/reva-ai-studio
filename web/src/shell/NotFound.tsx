import { ButtonLink } from '../ui/Button';
import { EmptyState } from '../ui/states';

export function NotFound() {
  return (
    <EmptyState
      title="There is no page at this address"
      detail="Check the address, or choose a page from the navigation."
      action={<ButtonLink to="/">Go to home</ButtonLink>}
    />
  );
}
