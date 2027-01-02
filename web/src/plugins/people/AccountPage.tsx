import { Link } from 'react-router';
import { initials } from '../../shell/persona';
import { useWorkspace } from '../../shell/workspace';
import { Icon, type IconName } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { StaffDetailsForm } from './StaffDetailsForm';

const places: readonly { to: string; icon: IconName; title: string; detail: string }[] = [
  { to: '/messages', icon: 'inbox', title: 'Messages', detail: 'News about your labs, requests and grades' },
  { to: '/settings/notifications', icon: 'bell', title: 'Notifications', detail: 'Where messages reach you, and your quiet hours' },
  { to: '/access-keys', icon: 'key', title: 'Access keys', detail: 'Use the class model from your own code' },
  { to: '/usage', icon: 'usage', title: 'AI usage', detail: 'How much you have used the AI models' },
];

export default function AccountPage() {
  const { person, paths } = useWorkspace();
  const open = places.filter((place) => paths.has(place.to));
  return (
    <>
      <PageHead title="My account" />
      <section aria-label="You" className="flex flex-wrap items-center gap-6 rounded-panel bg-side p-7 sm:p-9">
        <span
          aria-hidden="true"
          className="flex size-20 shrink-0 items-center justify-center rounded-pill bg-ink text-xl font-medium text-bg"
        >
          {initials(person.display_name)}
        </span>
        <div className="flex min-w-0 flex-col items-start gap-2">
          <h2 className="text-2xl font-medium tracking-[-0.035em] text-ink">{person.display_name}</h2>
          <p className="flex flex-wrap gap-1.5">
            {person.roles.map((role) => (
              <Pill key={role}>{role}</Pill>
            ))}
          </p>
        </div>
      </section>
      {person.roles.includes('Faculty') ? <StaffDetailsForm user={null} name={person.display_name} /> : null}
      {open.length === 0 ? null : (
        <ul aria-label="Account settings" className="grid gap-4 sm:grid-cols-2">
          {open.map((place) => (
            <li key={place.to}>
              <Link
                to={place.to}
                className="group flex h-full items-center gap-5 rounded-panel bg-bg p-6 text-ink no-underline shadow-cell hover:shadow-cell-active motion-safe:transition-shadow"
              >
                <span className="flex size-12 shrink-0 items-center justify-center rounded-pill bg-side">
                  <Icon name={place.icon} size={22} />
                </span>
                <span className="mr-auto flex min-w-0 flex-col gap-0.5">
                  <span className="text-md font-medium tracking-tight">{place.title}</span>
                  <span className="text-sm text-muted">{place.detail}</span>
                </span>
                <span className="text-muted group-hover:text-ink">
                  <Icon name="forward" size={16} />
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
