import { NavLink } from 'react-router';

const pages = [
  { path: '/clusterops', label: 'Overview' },
  { path: '/clusterops/servers', label: 'Servers' },
  { path: '/clusterops/spaces', label: 'Spaces' },
  { path: '/clusterops/access', label: 'People and access' },
  { path: '/clusterops/sessions', label: 'Fine-tuning sessions' },
  { path: '/clusterops/storage', label: 'Storage' },
  { path: '/clusterops/serving', label: 'Model serving' },
  { path: '/clusterops/models', label: 'Model files' },
  { path: '/clusterops/alerts', label: 'Alerts' },
  { path: '/clusterops/problems', label: 'Fix a problem' },
  { path: '/clusterops/runbooks', label: 'Runbooks' },
  { path: '/clusterops/history', label: 'Change history' },
];

export function ConsoleLinks() {
  return (
    <nav aria-label="Cluster console" className="flex flex-wrap gap-1 border-b border-line pb-2">
      {pages.map((page) => (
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
    </nav>
  );
}
