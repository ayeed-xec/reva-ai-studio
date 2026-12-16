import { queryOptions, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState, type FormEvent } from 'react';
import { useLocation } from 'react-router';
import { fetchSignInMethod, signInLocal } from '../api/client';
import { Button, ButtonLink } from '../ui/Button';
import { Field, TextInput } from '../ui/Field';
import { PageHead } from '../ui/PageHead';
import { QueryStatus } from './QueryStatus';
import { shellNavQuery } from './useShellNav';

const signInMethodQuery = queryOptions({
  queryKey: ['auth', 'sign-in-method'],
  queryFn: fetchSignInMethod,
  staleTime: Infinity,
});

function ProviderSignIn() {
  return (
    <div className="flex flex-col gap-3 rounded-lg border border-line bg-bg p-5 shadow-raised">
      <p className="text-sm text-text">Use the Microsoft account REVA University gave you.</p>
      <ButtonLink to="/api/auth/oidc/start" reloadDocument variant="primary">
        Sign in with your REVA account
      </ButtonLink>
    </div>
  );
}

function LocalSignIn() {
  const queryClient = useQueryClient();
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const signIn = useMutation({
    mutationFn: () => signInLocal(username.trim(), password),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: shellNavQuery.queryKey }),
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    signIn.mutate();
  }

  return (
    <form aria-label="Sign in" onSubmit={submit} className="flex flex-col gap-4 rounded-lg border border-line bg-bg p-5 shadow-raised">
      <Field label="Username">
        {(control) => (
          <TextInput
            {...control}
            autoComplete="username"
            required
            value={username}
            onChange={(event) => {
              setUsername(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="Password" error={signIn.error?.message}>
        {(control) => (
          <TextInput
            {...control}
            type="password"
            autoComplete="current-password"
            required
            value={password}
            onChange={(event) => {
              setPassword(event.target.value);
            }}
          />
        )}
      </Field>
      <Button type="submit" variant="primary" busy={signIn.isPending}>
        {signIn.isPending ? 'Signing in' : 'Sign in'}
      </Button>
    </form>
  );
}

function leftOnPurpose(state: unknown) {
  return typeof state === 'object' && state !== null && 'signedOut' in state && state.signedOut === true;
}

export function SignIn() {
  const method = useQuery(signInMethodQuery);
  const signedOut = leftOnPurpose(useLocation().state);
  useEffect(() => {
    document.title = 'Sign in · REVA AI Studio';
  }, []);
  return (
    <div className="mx-auto flex w-full max-w-sm flex-col gap-5 pt-6 sm:pt-16">
      {signedOut ? (
        <PageHead title="You are signed out" subtitle="Sign in again whenever you want to carry on." />
      ) : (
        <PageHead title="Sign in to REVA AI Studio" subtitle="Your session has ended or you have not signed in yet." />
      )}
      <QueryStatus query={method} loading="Checking how to sign in" failure="Sign-in is not available right now">
        {({ method: name, emergency }) =>
          name === 'oidc' ? (
            <>
              <ProviderSignIn />
              {emergency ? (
                <details className="text-sm text-muted">
                  <summary className="cursor-pointer">Administrator password sign-in</summary>
                  <p className="my-2">Only for administrators who have been given a studio password.</p>
                  <LocalSignIn />
                </details>
              ) : null}
            </>
          ) : name === 'emergency_only' ? (
            <>
              <div role="alert" className="rounded-box border border-line bg-bg p-4 text-sm text-text">
                Single sign-on is not working right now, so REVA accounts cannot sign in. Only the emergency
                administrator can sign in until an administrator fixes it in Administration, Sign-in.
              </div>
              <LocalSignIn />
            </>
          ) : (
            <LocalSignIn />
          )
        }
      </QueryStatus>
    </div>
  );
}
