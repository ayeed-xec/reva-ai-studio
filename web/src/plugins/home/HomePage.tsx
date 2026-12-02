import { Link } from 'react-router';
import { personaLabels } from '../../shell/persona';
import { useWorkspace, type WorkspaceSection } from '../../shell/workspace';
import { Icon } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';

function withoutHome(sections: readonly WorkspaceSection[]) {
  return sections
    .map((section) => ({ ...section, links: section.links.filter((link) => link.plugin !== 'home') }))
    .filter((section) => section.links.length > 0);
}

export default function HomePage() {
  const { person, sections } = useWorkspace();
  const areas = withoutHome(sections);
  const firstName = person.display_name.trim().split(/\s+/).at(0) ?? person.display_name;
  return (
    <>
      <PageHead title={`Welcome, ${firstName}`} subtitle={`${personaLabels[person.persona]} workspace`} />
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
