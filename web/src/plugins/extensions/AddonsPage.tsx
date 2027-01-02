import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { pagesQuery, type AddonPage } from './api';
import { FacultyAddAddon } from './FacultyAddAddon';

function bySection(pages: readonly AddonPage[]) {
  const sections = new Map<string, AddonPage[]>();
  for (const page of pages) {
    sections.set(page.section, [...(sections.get(page.section) ?? []), page]);
  }
  return [...sections];
}

export default function AddonsPage() {
  const pages = useQuery(pagesQuery);
  const rights = useRights();
  const [adding, setAdding] = useState(false);
  const mayAdd = rights.everywhere('extensions.install') && !rights.everywhere('admin.configure');
  return (
    <>
      <PageHead
        title="Add-ons"
        subtitle="Extra pages your university has added to the studio."
        actions={
          mayAdd && !adding ? (
            <Button
              variant="primary"
              onClick={() => {
                setAdding(true);
              }}
            >
              Add an add-on for your classes
            </Button>
          ) : undefined
        }
      />
      {mayAdd && adding ? (
        <FacultyAddAddon
          onClose={() => {
            setAdding(false);
          }}
        />
      ) : null}
      <QueryStatus query={pages} loading="Loading add-ons" failure="The add-ons could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No add-ons are available to you yet"
              detail="The AI Lab administrators choose which add-ons the studio offers. Ask them if your course needs one."
            />
          ) : (
            bySection(list).map(([section, entries]) => (
              <section key={section} aria-label={section} className="flex flex-col gap-4">
                <h2 className="text-md font-medium tracking-tight text-ink">{section}</h2>
                <ul className="grid gap-4 sm:grid-cols-2">
                  {entries.map((page) => (
                    <li key={`${page.extension_id} ${page.path}`}>
                      <Link
                        to={`/addons/${page.extension_id}${page.path}`}
                        aria-label={page.label}
                        className="group flex h-full items-center gap-5 rounded-panel bg-bg p-6 text-ink no-underline shadow-cell hover:shadow-cell-active motion-safe:transition-shadow"
                      >
                        <span className="flex size-12 shrink-0 items-center justify-center rounded-pill bg-side">
                          <Icon name="puzzle" size={22} />
                        </span>
                        <span className="mr-auto flex min-w-0 flex-col gap-0.5">
                          <span className="text-md font-medium tracking-tight">{page.label}</span>
                          <span className="text-sm text-muted">From {page.extension_name}</span>
                        </span>
                        <span className="text-muted group-hover:text-ink">
                          <Icon name="forward" size={16} />
                        </span>
                      </Link>
                    </li>
                  ))}
                </ul>
              </section>
            ))
          )
        }
      </QueryStatus>
    </>
  );
}
