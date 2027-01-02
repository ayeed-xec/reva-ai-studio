import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { formatMoment, signInQuery, type SignInSettingsView } from "./api";
import { SignInForm } from "./SignInForm";
import { AcceptedPeople, GroupRoles } from "./SignInRules";
import { SignInSteps } from "./SignInSteps";

const sourceLabels = {
  file: "From the server configuration file",
  studio: "Saved in the studio",
  default: "Built-in default",
} as const;

function InForce({ view }: { view: SignInSettingsView }) {
  const { now } = view;
  return (
    <Panel
      title="How people sign in now"
      actions={<Pill tone="info">{sourceLabels[now.source]}</Pill>}
    >
      <div className="flex flex-col gap-2 text-sm text-text">
        <p>
          {now.method === "oidc"
            ? "People sign in with their Microsoft account through single sign-on."
            : now.method === "emergency_only"
              ? "Only the emergency administrator can sign in."
              : "People sign in with a username and password kept by the studio."}
          {now.turned_on === null
            ? null
            : ` Turned on by ${now.turned_on.saved_by} on ${formatMoment(now.turned_on.saved_at)}.`}
        </p>
        {now.failed_to_start ? (
          <p role="alert" className="font-medium text-err">
            The saved single sign-on could not start, so only the emergency
            administrator can sign in. Check the settings, test them and turn them
            on again.
          </p>
        ) : null}
        {view.draft === null ? null : (
          <p className={view.draft.differs ? "font-medium text-warn" : "text-text"}>
            {view.draft.differs
              ? "The saved settings below are not in force yet. Test them and turn them on to change how people sign in."
              : "The saved settings below are the ones in force now."}
          </p>
        )}
        {view.emergency_admin === null ? null : (
          <p className="text-muted">
            {`The emergency administrator ${view.emergency_admin} can always sign in with a password, even while single sign-on is on.`}
          </p>
        )}
      </div>
    </Panel>
  );
}

export default function SignInSettingsPage() {
  const view = useQuery({
    ...signInQuery,
    refetchOnWindowFocus: true,
    refetchInterval: (query) =>
      query.state.data?.draft?.test_waiting === true ? 2000 : false,
  });
  return (
    <>
      <PageHead
        title="Sign-in"
        subtitle="New sign-in settings change nothing until you test them and turn them on."
      />
      <QueryStatus
        query={view}
        loading="Loading the sign-in settings"
        failure="The sign-in settings could not be loaded"
      >
        {(loaded) => (
          <div className="flex flex-col gap-6">
            <InForce view={loaded} />
            <SignInForm
              key={loaded.draft?.saved.saved_at ?? "new"}
              view={loaded}
            />
            {loaded.draft === null ? null : (
              <SignInSteps
                draft={loaded.draft}
                emergencyAdmin={loaded.emergency_admin}
              />
            )}
            <AcceptedPeople
              key={JSON.stringify([
                loaded.rules.accepted_domains,
                loaded.rules.default_role,
              ])}
              rules={loaded.rules}
            />
            <GroupRoles rules={loaded.rules} />
          </div>
        )}
      </QueryStatus>
    </>
  );
}
