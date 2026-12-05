import { useQuery } from '@tanstack/react-query';
import { NavLink } from 'react-router';
import { areasQuery } from './api';

const groups = [
  {
    title: 'Health',
    pages: [
      { path: '/clusterops', label: 'Overview' },
      { path: '/clusterops/servers', label: 'Servers' },
      { path: '/clusterops/spaces', label: 'Spaces' },
      { path: '/clusterops/alerts', label: 'Alerts' },
      { path: '/clusterops/problems', label: 'Fix a problem' },
    ],
  },
  {
    title: 'Models',
    pages: [
      { path: '/clusterops/serving', label: 'Model serving' },
      { path: '/clusterops/models', label: 'Model files' },
    ],
  },
  { title: 'Storage', pages: [{ path: '/clusterops/storage', label: 'Storage' }] },
  { title: 'Sessions', pages: [{ path: '/clusterops/sessions', label: 'Fine-tuning sessions' }] },
  {
    title: 'History',
    pages: [
      { path: '/clusterops/history', label: 'Change history' },
      { path: '/clusterops/runbooks', label: 'Runbooks' },
    ],
  },
];

export function PracticeBar() {
  const areas = useQuery(areasQuery);
  if (areas.data?.dry_run_only !== true) {
    return null;
  }
  return (
    <p
      role="note"
      aria-label="Console practice mode"
      className="rounded-box border border-line bg-info-bg px-4 py-3 text-sm text-info"
    >
      <strong>Practice mode:</strong> changes made in this console are checked and written to Change history, but
      nothing is sent to the cluster, so downloads, copies, folder checks and serving changes do not happen.
      Fine-tuning, bookings and the training queue are not part of practice mode and start real jobs. When the
      readiness checks on the Overview pass, ask IT to turn practice mode off in the server configuration file.
    </p>
  );
}

export function ConsoleLinks() {
  return (
    <>
      <nav aria-label="Cluster console" className="flex flex-wrap gap-x-6 gap-y-2 border-b border-line pb-2">
        {groups.map((group) => (
          <div key={group.title} role="group" aria-label={group.title} className="flex flex-col gap-1">
            <span className="px-3 text-xs font-semibold tracking-wide text-muted uppercase">{group.title}</span>
            <div className="flex flex-wrap gap-1">
              {group.pages.map((page) => (
                <NavLink
                  key={page.path}
                  to={page.path}
                  end
                  className={({ isActive }) =>
                    `rounded-box px-3 py-1.5 text-sm font-medium no-underline ${isActive ? 'bg-hover text-ink' : 'text-muted hover:bg-hover'}`
                  }
                >
                  {page.label}
                </NavLink>
              ))}
            </div>
          </div>
        ))}
      </nav>
      <PracticeBar />
    </>
  );
}
