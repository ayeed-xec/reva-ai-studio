import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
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
  return (
    <>
      <PageHead title="Add-ons" subtitle="Extra pages your university has added to the studio. Pick one to open it." />
      {rights.everywhere('extensions.install') && !rights.everywhere('admin.configure') ? <FacultyAddAddon /> : null}
      <QueryStatus query={pages} loading="Loading add-ons" failure="The add-ons could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No add-ons are available to you yet"
              detail="The AI Lab administrators choose which add-ons the studio offers. Ask them if your course needs one."
            />
          ) : (
            bySection(list).map(([section, entries]) => (
              <Panel key={section} title={section}>
                <ul className="flex flex-col gap-2">
                  {entries.map((page) => (
                    <li key={`${page.extension_id} ${page.path}`}>
                      <Link
                        to={`/addons/${page.extension_id}${page.path}`}
                        className="text-sm font-medium text-action hover:underline"
                      >
                        {page.label}
                      </Link>
                      <span className="text-sm text-muted"> from {page.extension_name}</span>
                    </li>
                  ))}
                </ul>
              </Panel>
            ))
          )
        }
      </QueryStatus>
    </>
  );
}
