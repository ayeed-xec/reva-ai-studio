import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useWorkspace } from '../../shell/workspace';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { currentUserQuery } from '../../shell/useRights';
import { cardsFor, nextStepOf } from './cards';

const leads: Readonly<Record<string, string>> = {
  Student: 'Open your labs, submit your work and see your grades.',
  Faculty: 'Set up your batches, build a lab, publish it and grade submissions.',
  Researcher: 'Book a GPU and fine-tune your models.',
  Admin: 'Watch the GPUs, decide who can do what and check the models the studio serves.',
};

function welcome(roles: readonly string[]) {
  const lead = roles.flatMap((role) => leads[role] ?? []).join(' ');
  return {
    subtitle: roles.length === 0 ? 'Your workspace' : `${roles.join(' and ')} workspace`,
    lead: lead === '' ? 'Everything your roles give you is listed below.' : lead,
  };
}

export default function HomePage() {
  const { person, sections } = useWorkspace();
  const current = useQuery(currentUserQuery);
  const openPaths = new Set(sections.flatMap((section) => section.links.map((link) => link.path)));
  const firstName = person.display_name.trim().split(/\s+/).at(0) ?? person.display_name;
  const { subtitle, lead } = welcome(person.roles);
  return (
    <>
      <PageHead title={`Welcome, ${firstName}`} subtitle={subtitle} />
      <p className="max-w-prose text-sm text-text">{lead}</p>
      <QueryStatus query={current} loading="Loading your workspace" failure="Your workspace could not be loaded">
        {({ permissions }) => {
          const groups = cardsFor(new Set(permissions), openPaths);
          const next = nextStepOf(groups);
          if (next === null) {
            return (
              <EmptyState
                title="No studio areas are open to you yet"
                detail="Labs, GPU booking and the other areas of REVA AI Studio appear here once your faculty member or the AI Lab administrators give your account a role."
              />
            );
          }
          return (
            <>
              <Panel title="Your next step">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <p className="max-w-prose text-sm text-text">{next.detail}</p>
                  <ButtonLink variant="primary" to={next.path}>
                    {next.title}
                  </ButtonLink>
                </div>
              </Panel>
              <div className="grid grid-cols-[repeat(auto-fit,minmax(260px,1fr))] gap-4">
                {groups.map((section) => (
                  <Panel key={section.group} title={section.group} flush>
                    <ul>
                      {section.cards.map((card) => (
                        <li key={card.path} className="border-b border-line last:border-b-0">
                          <Link to={card.path} className="flex flex-col gap-0.5 px-3.5 py-2.5 no-underline hover:bg-hover">
                            <span className="text-sm font-medium text-ink">{card.title}</span>
                            <span className="text-xs text-muted">{card.detail}</span>
                          </Link>
                        </li>
                      ))}
                    </ul>
                  </Panel>
                ))}
              </div>
            </>
          );
        }}
      </QueryStatus>
    </>
  );
}
