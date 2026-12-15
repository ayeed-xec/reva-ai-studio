import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { useWorkspace } from '../../shell/workspace';
import { StaffDetailsForm } from './StaffDetailsForm';

export default function AccountPage() {
  const { person } = useWorkspace();
  const mentor = person.roles.includes('Faculty');
  return (
    <div className="flex flex-col gap-4">
      <PageHead title="My account" subtitle="Your name, your role and how the studio reaches you." />
      <Panel title="You">
        <dl className="grid gap-2 text-sm md:grid-cols-[10rem_1fr]">
          <dt className="text-muted">Name</dt>
          <dd>{person.display_name}</dd>
          <dt className="text-muted">Role</dt>
          <dd>{person.roles.join(', ')}</dd>
        </dl>
      </Panel>
      {mentor ? <StaffDetailsForm user={null} name={person.display_name} /> : null}
      <Panel title="Notifications">
        <p className="mb-3 text-sm text-muted">Choose which messages the studio sends you.</p>
        <ButtonLink to="/settings/notifications">My notifications</ButtonLink>
      </Panel>
    </div>
  );
}
