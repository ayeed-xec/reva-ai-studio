import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef } from 'react';
import { NavLink, useLocation } from 'react-router';
import { areasQuery } from './api';
import { Notice } from './Notice';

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
  { title: 'Sessions', pages: [{ path: '/clusterops/sessions', label: 'Sessions' }] },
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
    <Notice tone="info" role="note" label="Console practice mode">
      <strong className="font-semibold">Practice mode:</strong> changes made in this console are checked and written to
      Change history, but nothing is sent to the cluster, so downloads, copies, folder checks and serving changes do not
      happen. Fine-tuning, bookings and the training queue are not part of practice mode and start real jobs.
      <details className="mt-1">
        <summary className="cursor-pointer font-medium">How to turn it off</summary>
        When the readiness checks on the Overview pass, ask IT to turn practice mode off in the server configuration
        file.
      </details>
    </Notice>
  );
}

export function ConsoleLinks() {
  const bar = useRef<HTMLElement>(null);
  const { pathname } = useLocation();
  useEffect(() => {
    const link = bar.current?.querySelector<HTMLElement>('[aria-current="page"]');
    if (bar.current !== null && link !== undefined && link !== null) {
      bar.current.scrollLeft = link.offsetLeft - (bar.current.clientWidth - link.offsetWidth) / 2;
    }
  }, [pathname]);
  return (
    <>
      <nav ref={bar} aria-label="Cluster console" className="relative flex gap-3 overflow-x-auto rounded-pill bg-side p-1">
        {groups.map((group) => (
          <div key={group.title} role="group" aria-label={group.title} className="flex shrink-0 gap-0.5">
            {group.pages.map((page) => (
              <NavLink
                key={page.path}
                to={page.path}
                end={page.path === '/clusterops'}
                className={({ isActive }) =>
                  `rounded-pill px-3 py-1.5 text-sm font-medium whitespace-nowrap no-underline ${isActive ? 'bg-bg text-ink shadow-card' : 'text-muted hover:bg-bg/60 hover:text-ink'}`
                }
              >
                {page.label}
              </NavLink>
            ))}
          </div>
        ))}
      </nav>
      <PracticeBar />
    </>
  );
}
