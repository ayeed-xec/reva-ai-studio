import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { failApi, serveApi } from '../../mocks/handlers';
import { r0FacultyNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import {
  adminConsoleNav,
  adminHandlers,
  failedBackups,
  freshBackups,
  lastNightsBackup,
  staleBackups,
} from './admin.fixtures';

const path = '/admin/backups';

beforeEach(() => {
  server.use(...adminHandlers);
});

function lastBackup() {
  return screen.findByRole('region', { name: 'Last successful backup' });
}

describe('backups', () => {
  it('shows_the_last_successful_backup_and_the_recent_runs_without_a_warning', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const last = await lastBackup();
    expect(within(last).getByText('17 Dec 2026, 02:34')).toBeInTheDocument();
    expect(within(last).getByText('50.0 MB')).toBeInTheDocument();
    expect(within(last).getByText('146')).toBeInTheDocument();
    expect(within(last).getByText('1,204')).toBeInTheDocument();
    expect(within(last).getByText('Not set up')).toBeInTheDocument();
    const runs = screen.getByRole('table', { name: 'Recent backup runs' });
    expect(within(runs).getByText('Succeeded')).toBeInTheDocument();
    expect(within(runs).getByText('4 min')).toBeInTheDocument();
    expect(within(runs).getByText('studio-backup-20261216T210002Z.tar')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('warns_when_the_newest_successful_backup_is_too_old', async () => {
    server.use(serveApi('/api/admin/backups', staleBackups));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent(
      "The newest successful backup is more than 26 hours old, so last night's backup did not run or did not finish. Ask IT to check the studio-backup job on the cluster.",
    );
    expect(within(await lastBackup()).getByText('17 Dec 2026, 02:34')).toBeInTheDocument();
  });

  it('warns_when_the_last_run_failed_and_shows_why', async () => {
    server.use(serveApi('/api/admin/backups', failedBackups));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent(
      "The last backup failed, so the studio's newest data is not backed up.",
    );
    const runs = screen.getByRole('table', { name: 'Recent backup runs' });
    expect(within(runs).getByText('Failed')).toBeInTheDocument();
    expect(within(runs).getByText(/pg_dump failed: connection to server/)).toBeInTheDocument();
    expect(within(runs).getByText('Succeeded')).toBeInTheDocument();
  });

  it('says_when_no_backup_has_run', async () => {
    server.use(
      serveApi('/api/admin/backups', {
        state: 'never',
        warning: 'No successful backup has been recorded yet',
        last_success: null,
        runs: [],
      }),
    );
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('No successful backup has been recorded yet.');
    expect(screen.getByRole('heading', { name: 'No backup has run yet' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('says_when_backups_ran_but_none_succeeded', async () => {
    server.use(serveApi('/api/admin/backups', { ...failedBackups, last_success: null, runs: failedBackups.runs.slice(0, 1) }));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByText('No backup has succeeded yet.')).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Recent backup runs' })).toHaveTextContent('Failed');
  });

  it('shows_a_failed_second_copy_and_a_removed_archive', async () => {
    const copied = { ...lastNightsBackup, copy: 'failed', copy_error: '/mnt/offsite: is not a directory' };
    const removed = { ...lastNightsBackup, id: '0190c4a2-9999-7000-8000-000000000003', archive_removed: true };
    server.use(serveApi('/api/admin/backups', { ...freshBackups, last_success: copied, runs: [copied, removed] }));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(within(await lastBackup()).getByText('Copy failed')).toBeInTheDocument();
    const runs = screen.getByRole('table', { name: 'Recent backup runs' });
    expect(within(runs).getByText('The second copy was not made: /mnt/offsite: is not a directory')).toBeInTheDocument();
    expect(
      within(runs).getByText('This archive has been removed to make room for newer backups.'),
    ).toBeInTheDocument();
  });

  it('offers_no_way_to_download_or_restore_an_archive', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const main = within(await screen.findByRole('main'));
    await lastBackup();
    expect(main.queryAllByRole('button')).toEqual([]);
    const tabs = main.getByRole('navigation', { name: 'Settings pages' });
    expect(main.queryAllByRole('link').filter((link) => !tabs.contains(link))).toEqual([]);
  });

  it('offers_retry_when_the_backups_cannot_be_loaded', async () => {
    server.use(failApi('/api/admin/backups', 503, 'The admin records could not be read or saved.'));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('The admin records could not be read or saved.');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('denies_a_faculty_member', async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
