import { Link } from 'react-router';
import { useWorkspace, type WorkspaceSection } from '../../shell/workspace';
import { Icon } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';

const leads: Readonly<Record<string, string>> = {
  Student: 'Chat with the student model and see which parts of the studio are ready to use.',
  Faculty: 'Try the student model your classes will use, and follow what each release brings to your courses.',
  Researcher: 'Research tools arrive in a later release. Your account is ready for them.',
  Admin: 'Watch the GPUs, see who has signed in and check the models the studio serves.',
};

function welcome(roles: readonly string[]) {
  const lead = roles.flatMap((role) => leads[role] ?? []).join(' ');
  return {
    subtitle: roles.length === 0 ? 'Your workspace' : `${roles.join(' and ')} workspace`,
    lead: lead === '' ? 'Everything your roles give you is listed below.' : lead,
  };
}

function withoutHome(sections: readonly WorkspaceSection[]) {
  return sections
    .map((section) => ({ ...section, links: section.links.filter((link) => link.plugin !== 'home') }))
    .filter((section) => section.links.length > 0);
}

export default function HomePage() {
  const { person, sections } = useWorkspace();
  const areas = withoutHome(sections);
  const firstName = person.display_name.trim().split(/\s+/).at(0) ?? person.display_name;
  const { subtitle, lead } = welcome(person.roles);
  return (
    <>
      <PageHead title={`Welcome, ${firstName}`} subtitle={subtitle} />
      <p className="max-w-prose text-sm text-text">{lead}</p>
      {areas.length === 0 ? (
        <EmptyState
          title="No studio areas are open to you yet"
          detail="Labs, GPU booking and the other areas of REVA AI Studio appear here once your faculty member or the AI Lab administrators give your account access."
        />
      ) : (
        <div className="grid grid-cols-[repeat(auto-fit,minmax(260px,1fr))] gap-4">
          {areas.map((section) => (
            <Panel key={section.title ?? ''} title={section.title ?? 'General'} flush>
              <ul>
                {section.links.map((link) => (
                  <li key={link.path} className="border-b border-line last:border-b-0">
                    <Link
                      to={link.path}
                      className="flex items-center gap-2.5 px-3.5 py-2.5 text-sm text-ink no-underline hover:bg-hover"
                    >
                      <Icon name={link.icon} />
                      {link.label}
                    </Link>
                  </li>
                ))}
              </ul>
            </Panel>
          ))}
        </div>
      )}
    </>
  );
}
