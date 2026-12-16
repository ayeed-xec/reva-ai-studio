import { queryOptions, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useId, useState, type FormEvent } from 'react';
import { useLocation } from 'react-router';
import { fetchSignInMethod, signInLocal } from '../api/client';
import { Button, ButtonLink, buttonClass } from '../ui/Button';
import { TextInput } from '../ui/Field';
import revaMark from './reva-mark.svg';
import { QueryStatus } from './QueryStatus';
import { shellNavQuery } from './useShellNav';

const signInMethodQuery = queryOptions({
  queryKey: ['auth', 'sign-in-method'],
  queryFn: fetchSignInMethod,
  staleTime: Infinity,
});

function ProviderSignIn() {
  return (
    <div className="flex flex-col gap-3">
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
  const [showPassword, setShowPassword] = useState(false);
  const errorId = useId();
  const passwordId = useId();
  const signIn = useMutation({
    mutationFn: () => signInLocal(username.trim(), password),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: shellNavQuery.queryKey }),
  });
  const failed = signIn.isError;
  const invalid = failed
    ? { 'aria-invalid': true, 'aria-describedby': errorId }
    : { 'aria-invalid': false, 'aria-describedby': undefined };

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    signIn.mutate();
  }

  return (
    <form aria-label="Sign in" onSubmit={submit} className="flex flex-col gap-4">
      {failed ? (
        <div
          id={errorId}
          role="alert"
          className="flex gap-2 rounded-box border border-err/30 bg-err-bg px-3 py-2 text-sm text-err motion-safe:animate-fade-in"
        >
          <span aria-hidden="true" className="font-bold">
            !
          </span>
          <span>{signIn.error.message}</span>
        </div>
      ) : null}
      <div className="flex flex-col gap-1">
        <label htmlFor={`${passwordId}-user`} className="text-xs font-semibold text-ink">
          Username
        </label>
        <TextInput
          id={`${passwordId}-user`}
          {...invalid}
          autoComplete="username"
          required
          value={username}
          onChange={(event) => {
            setUsername(event.target.value);
          }}
        />
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={passwordId} className="text-xs font-semibold text-ink">
          Password
        </label>
        <div className="flex gap-2 [&>input]:min-w-0 [&>input]:flex-1">
          <TextInput
            id={passwordId}
            {...invalid}
            type={showPassword ? 'text' : 'password'}
            autoComplete="current-password"
            required
            value={password}
            onChange={(event) => {
              setPassword(event.target.value);
            }}
          />
          <button
            type="button"
            aria-pressed={showPassword}
            aria-controls={passwordId}
            onClick={() => {
              setShowPassword((now) => !now);
            }}
            className={buttonClass('secondary')}
          >
            {showPassword ? 'Hide' : 'Show'}
          </button>
        </div>
      </div>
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
    <div className="flex flex-1 items-center justify-center py-8">
      <div className="flex w-full max-w-sm flex-col gap-5 rounded-lg border border-line bg-bg p-6 shadow-raised motion-safe:animate-pop-in sm:p-8">
        <div className="flex flex-col items-center gap-3 text-center">
          <img src={revaMark} alt="" width="40" height="40" className="size-10" />
          <div className="flex flex-col gap-1">
            <h1 className="text-xl font-semibold tracking-tight text-ink">
              {signedOut ? 'You are signed out' : 'Sign in to REVA AI Studio'}
            </h1>
            <p className="text-sm text-muted">
              {signedOut
                ? 'Sign in again whenever you want to carry on.'
                : 'Your session has ended or you have not signed in yet.'}
            </p>
          </div>
        </div>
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
    </div>
  );
}
