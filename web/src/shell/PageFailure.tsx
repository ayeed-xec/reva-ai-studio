import { ErrorState } from '../ui/states';

export function PageFailure() {
  return (
    <ErrorState
      title="This page failed to load"
      detail="REVA AI Studio may have been updated since you opened it. Reload to fetch the latest version."
      retryLabel="Reload page"
      onRetry={() => {
        window.location.reload();
      }}
    />
  );
}
