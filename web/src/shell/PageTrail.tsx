import { useEffect } from 'react';
import { Link, useLocation } from 'react-router';
import { whereYouAre, useWorkspace } from './workspace';

const product = 'REVA AI Studio';

const crumbLink =
  'rounded-box text-muted no-underline hover:text-ink hover:underline focus-visible:outline-2 focus-visible:outline-action';

const tabLink =
  'relative -mb-px inline-flex h-9 items-center whitespace-nowrap border-b-2 border-transparent px-3 text-sm font-medium text-muted no-underline hover:text-ink focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-action aria-[current=page]:border-brand aria-[current=page]:text-ink';

export function PageTrail() {
  const { sections } = useWorkspace();
  const { pathname } = useLocation();
  const where = whereYouAre(sections, pathname);

  const pageTitle = pathname === '/' ? 'Home' : where?.page.label;
  useEffect(() => {
    document.title = pageTitle === undefined ? product : `${pageTitle} · ${product}`;
  }, [pageTitle]);

  if (where === null || pathname === '/') {
    return null;
  }
  const { section, link, page, exact } = where;
  const inFamily = link.tabsLabel !== null;
  return (
    <div className="flex flex-col gap-3">
      <nav aria-label="Breadcrumb">
        <ol className="flex flex-wrap items-center gap-1.5 text-xs text-muted">
          <li>
            <Link to="/" className={crumbLink}>
              Home
            </Link>
          </li>
          {section.title === null ? null : (
            <li className="flex items-center gap-1.5">
              <span aria-hidden="true">/</span>
              <span>{section.title}</span>
            </li>
          )}
          {inFamily && link.label !== page.label ? (
            <li className="flex items-center gap-1.5">
              <span aria-hidden="true">/</span>
              <Link to={link.path} className={crumbLink}>
                {link.label}
              </Link>
            </li>
          ) : null}
          <li className="flex items-center gap-1.5">
            <span aria-hidden="true">/</span>
            {exact ? (
              <span aria-current="page" className="font-medium text-ink">
                {page.label}
              </span>
            ) : (
              <Link to={page.path} className={crumbLink}>
                {page.label}
              </Link>
            )}
          </li>
        </ol>
      </nav>
      {inFamily && exact ? (
        <nav aria-label={link.tabsLabel ?? link.label} className="overflow-x-auto border-b border-line">
          <ul className="flex gap-1">
            {link.pages.map((member) => (
              <li key={member.path}>
                <Link to={member.path} aria-current={member === page ? 'page' : undefined} className={tabLink}>
                  {member.tab ?? member.label}
                </Link>
              </li>
            ))}
          </ul>
        </nav>
      ) : null}
    </div>
  );
}
