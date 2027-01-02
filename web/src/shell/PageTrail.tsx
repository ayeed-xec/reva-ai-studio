import { useEffect, useRef } from 'react';
import { Link, useLocation } from 'react-router';
import { useShellStore } from './shellStore';
import { isLargeFamily, whereYouAre, useWorkspace } from './workspace';

const product = 'REVA AI Studio';

const crumbLink =
  'rounded-box text-muted no-underline hover:text-ink hover:underline focus-visible:outline-2 focus-visible:outline-action';

const tabLink =
  'inline-flex h-9 items-center whitespace-nowrap rounded-pill px-4 text-sm font-medium text-muted no-underline hover:text-ink focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-action aria-[current=page]:bg-bg aria-[current=page]:text-ink aria-[current=page]:shadow-card';

function useWhere() {
  const { sections } = useWorkspace();
  const { pathname } = useLocation();
  return { pathname, where: whereYouAre(sections, pathname) };
}

export function PageTrail() {
  const { pathname, where } = useWhere();
  const pageTitle = pathname === '/' ? 'Home' : pathname === '/help' ? 'Help' : where?.page.label;
  useEffect(() => {
    document.title = pageTitle === undefined ? product : `${pageTitle} · ${product}`;
  }, [pageTitle]);

  if (pathname === '/') {
    return <span className="text-sm font-medium text-ink">Home</span>;
  }
  if (where === null) {
    return pageTitle === undefined ? null : <span className="text-sm font-medium text-ink">{pageTitle}</span>;
  }
  const { section, link, page, exact } = where;
  const inFamily = link.tabsLabel !== null;
  return (
    <nav aria-label="Breadcrumb" className="min-w-0 group-has-data-page-bar/bar:hidden">
      <ol className="flex items-center gap-1.5 text-sm whitespace-nowrap text-muted">
        <li>
          <Link to="/" className={crumbLink}>
            Home
          </Link>
        </li>
        {section.title === null ? null : (
          <li className="flex items-center gap-1.5 max-sm:hidden">
            <span aria-hidden="true">/</span>
            <span>{section.title}</span>
          </li>
        )}
        {inFamily && link.label !== page.label ? (
          <li className="flex items-center max-sm:hidden gap-1.5">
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
  );
}

export function PageTabs() {
  const { pathname, where } = useWhere();
  const collapsed = useShellStore((state) => state.navCollapsed);
  const strip = useRef<HTMLElement>(null);
  useEffect(() => {
    const here = strip.current?.querySelector<HTMLElement>('[aria-current="page"]');
    if (strip.current !== null && here !== null && here !== undefined) {
      strip.current.scrollLeft = Math.max(0, here.offsetLeft - 48);
    }
  }, [pathname]);
  if (where === null || pathname === '/' || !where.exact || where.link.tabsLabel === null) {
    return null;
  }
  const { link, page } = where;
  return (
    <nav ref={strip} data-page-tabs="" aria-label={link.tabsLabel ?? link.label} className={`relative -order-1 overflow-x-auto group-has-data-fill/main:px-6 group-has-data-fill/main:pt-1 ${isLargeFamily(link) && !collapsed ? 'md:hidden' : ''}`}>
      <ul className="inline-flex gap-0.5 rounded-lg bg-side p-1 sm:flex-wrap">
        {link.pages.map((member) => (
          <li key={member.path}>
            <Link to={member.path} aria-current={member === page ? 'page' : undefined} className={tabLink}>
              {member.tab ?? member.label}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}
