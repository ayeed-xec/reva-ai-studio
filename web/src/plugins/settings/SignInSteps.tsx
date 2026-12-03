import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Button } from "../../ui/Button";
import { Panel } from "../../ui/Panel";
import { useToasts } from "../../ui/toasts";
import {
  formatMoment,
  signInQuery,
  startSignInTest,
  turnOnSignIn,
  type SignInDraft,
} from "./api";

function TestOutcome({ draft }: { draft: SignInDraft }) {
  if (draft.test_waiting) {
    return (
      <p className="text-sm text-text">
        Waiting for the test in the other tab. Come back here when it finishes.
      </p>
    );
  }
  if (draft.test === null) {
    return <p className="text-sm text-muted">Not tested yet.</p>;
  }
  if (draft.test.result === "passed") {
    return (
      <p className="text-sm font-medium text-ok">
        Passed. {draft.test.account} signed in on {formatMoment(draft.test.at)}.
      </p>
    );
  }
  return (
    <p role="alert" className="text-sm font-medium text-err">
      Failed. {draft.test.reason}
    </p>
  );
}

function TestStep({ draft }: { draft: SignInDraft }) {
  const queryClient = useQueryClient();
  const test = useMutation({
    mutationFn: startSignInTest,
    onSuccess: () =>
      queryClient.invalidateQueries({ queryKey: signInQuery.queryKey }),
  });
  return (
    <Panel title="Step 2. Test sign-in">
      <div className="flex flex-col gap-3">
        <p className="text-sm text-text">
          Check that the studio can reach Microsoft, then sign in once in a new
          tab with your own Microsoft account. Nobody else is affected.
        </p>
        <div className="flex flex-wrap items-center gap-3">
          <Button
            disabled={test.isPending}
            onClick={() => {
              test.mutate();
            }}
          >
            {test.isPending ? "Checking Microsoft" : "Test sign-in"}
          </Button>
          {test.data === undefined ? null : (
            <a
              href={test.data}
              target="_blank"
              rel="noreferrer"
              className="text-sm font-medium text-action"
            >
              Open the test sign-in in a new tab
            </a>
          )}
        </div>
        {test.error === null ? (
          <TestOutcome draft={draft} />
        ) : (
          <p role="alert" className="text-sm font-medium text-err">
            {test.error.message}
          </p>
        )}
      </div>
    </Panel>
  );
}

export function SignInSteps({ draft }: { draft: SignInDraft }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const entra = draft.mode === "entra";
  const ready = !entra || draft.test?.result === "passed";
  const turnOn = useMutation({
    mutationFn: turnOnSignIn,
    onSuccess: (view) => {
      queryClient.setQueryData(signInQuery.queryKey, view);
      showToast(
        "The new sign-in settings are on. People already signed in stay signed in.",
        "ok",
      );
    },
  });
  return (
    <>
      {entra ? <TestStep draft={draft} /> : null}
      <Panel title={entra ? "Step 3. Turn on" : "Step 2. Turn on"}>
        <div className="flex flex-col gap-3">
          <p className="text-sm text-text">
            {ready
              ? "Everyone who signs in from now on uses the saved draft. The emergency administrator can still sign in with a password."
              : "Turn on is available once the test sign-in passes for the saved draft."}
          </p>
          <div>
            <Button
              variant="primary"
              disabled={!ready || turnOn.isPending}
              onClick={() => {
                turnOn.mutate();
              }}
            >
              {turnOn.isPending ? "Turning on" : "Turn on"}
            </Button>
          </div>
          {turnOn.error === null ? null : (
            <p role="alert" className="text-sm font-medium text-err">
              {turnOn.error.message}
            </p>
          )}
        </div>
      </Panel>
    </>
  );
}
