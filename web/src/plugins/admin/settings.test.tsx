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

beforeEach(() => {
  server.use(...adminHandlers);
});

describe('platform settings', () => {
  it('shows_each_setting_with_its_range_and_who_changed_it_last', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const inFlight = await screen.findByRole('spinbutton', { name: 'Requests in flight per student' });
    expect(inFlight).toHaveValue(1);
    expect(screen.getByRole('spinbutton', { name: 'Input cap per request' })).toHaveValue(512);
    expect(screen.getByText('Between 128 and 8192 tokens.')).toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: 'Students train on GPU in class' })).toHaveValue('no');
    expect(screen.getByText(/Last changed by Lakshmi Anand on/)).toBeInTheDocument();
  });

  it('says_when_the_defaults_are_still_in_force', async () => {
    server.use(http.get('*/api/admin/settings', () => HttpResponse.json({ ...savedSettings, changed: null })));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByText('Defaults are in force. Nobody has changed these settings yet.')).toBeInTheDocument();
  });

  it('saves_the_edited_settings_and_confirms_the_change_is_audited', async () => {
    const sent: PlatformSettings[] = [];
    server.use(
      http.put('*/api/admin/settings', async ({ request }) => {
        const settings = (await request.json()) as PlatformSettings;
        sent.push(settings);
        return HttpResponse.json({ ...savedSettings, settings, changed: { by: lakshmi, at: '2026-12-01T11:00:00Z' } });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    const inFlight = await screen.findByRole('spinbutton', { name: 'Requests in flight per student' });
    await user.clear(inFlight);
    await user.type(inFlight, '3');
    await user.selectOptions(screen.getByRole('combobox', { name: 'Students train on GPU in class' }), 'yes');
    await user.type(
      screen.getByRole('textbox', { name: 'How to reach the AI Lab administrators' }),
      ' ailab-help@example.edu, room 214 ',
    );
    await user.click(screen.getByRole('button', { name: 'Save settings' }));

    expect(await screen.findByText('Settings saved. The change is recorded in the audit log.')).toBeInTheDocument();
    expect(sent).toEqual([
      {
        ...savedSettings.settings,
        student_in_flight_requests: 3,
        students_train_on_gpu: true,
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
            message: 'Class group size must be between 1 and 100, not 120. Enter a value in that range and save again.',
          },
          { status: 422 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.click(await screen.findByRole('button', { name: 'Save settings' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('Class group size must be between 1 and 100, not 120.');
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
