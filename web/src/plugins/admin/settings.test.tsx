import { screen } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { failApi, holdApi } from '../../mocks/handlers';
import { r0FacultyNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import { adminConsoleNav, adminHandlers, lakshmi, savedSettings } from './admin.fixtures';
import type { PlatformSettings } from './api';

const path = '/admin/settings';
const contact = 'How to reach the AI Lab administrators';

beforeEach(() => {
  server.use(...adminHandlers);
});

describe('platform settings', () => {
  it('shows_only_the_setting_that_has_an_effect_and_who_saved_it_last', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('textbox', { name: contact })).toBeInTheDocument();
    expect(screen.queryByRole('combobox')).not.toBeInTheDocument();
    expect(screen.queryByRole('spinbutton')).not.toBeInTheDocument();
    expect(screen.getByText(/Last saved by Lakshmi Anand on/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save help contact' })).toBeDisabled();
  });

  it('says_when_the_contact_was_never_filled_in', async () => {
    server.use(http.get('*/api/admin/settings', () => HttpResponse.json({ ...savedSettings, changed: null })));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByText('Not filled in yet.')).toBeInTheDocument();
  });

  it('saves_the_contact_and_leaves_the_other_stored_values_alone', async () => {
    const sent: PlatformSettings[] = [];
    server.use(
      http.put('*/api/admin/settings', async ({ request }) => {
        const settings = (await request.json()) as PlatformSettings;
        sent.push(settings);
        return HttpResponse.json({ ...savedSettings, settings, changed: { by: lakshmi, at: '2026-12-01T11:00:00Z' } });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.type(
      await screen.findByRole('textbox', { name: contact }),
      ' ailab-help@example.edu, room 214 ',
    );
    expect(screen.getByText('Not saved yet.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Save help contact' }));

    expect(await screen.findByText('Help contact saved. Everyone sees it now.')).toBeInTheDocument();
    expect(sent).toEqual([
      {
        ...savedSettings.settings,
        admin_contact: 'ailab-help@example.edu, room 214',
      },
    ]);
  });

  it('shows_why_the_server_refused_the_settings', async () => {
    server.use(
      http.put('*/api/admin/settings', () =>
        HttpResponse.json(
          {
            code: 'invalid_setting',
            message: 'The help contact is too long. Shorten it and save again.',
          },
          { status: 422 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.type(await screen.findByRole('textbox', { name: contact }), 'room 214');
    await user.click(screen.getByRole('button', { name: 'Save help contact' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('The help contact is too long.');
  });

  it('shows_loading_while_the_settings_are_fetched', async () => {
    server.use(holdApi('/api/admin/settings'));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByText('Loading the settings')).toBeInTheDocument();
  });

  it('offers_retry_when_the_settings_cannot_be_loaded', async () => {
    server.use(failApi('/api/admin/settings', 503, 'The admin records could not be read or saved.'));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('The admin records could not be read or saved.');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('denies_a_faculty_member', async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
