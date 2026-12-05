import { screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { serveApi } from '../mocks/handlers';
import { adminNav, facultyNav, studentNav } from '../mocks/navigation';
import { server } from '../mocks/server';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';

const hidden = fixturePlugin('hidden', '/hidden', 'Hidden page');

describe('refused pages', () => {
  it('tells_a_student_who_can_grant_access', async () => {
    renderStudio({ plugins: [homePlugin, hidden.plugin], nav: studentNav, path: '/hidden' });

    expect(await screen.findByText(/Your REVA account does not include this area/)).toBeInTheDocument();
    expect(screen.getByText(/ask your faculty member or the AI Lab administrators/)).toBeInTheDocument();
  });

  it('never_sends_staff_to_a_faculty_member', async () => {
    renderStudio({ plugins: [homePlugin, hidden.plugin], nav: facultyNav, path: '/hidden' });

    expect(await screen.findByText(/Your role does not include this area/)).toBeInTheDocument();
    expect(screen.queryByText(/faculty member/)).not.toBeInTheDocument();
  });

  it('says_where_an_admin_turns_a_feature_back_on', async () => {
    renderStudio({ plugins: [homePlugin, hidden.plugin], nav: { ...adminNav, off: ['hidden'] }, path: '/hidden' });

    expect(await screen.findByRole('heading', { name: 'This feature is turned off' })).toBeInTheDocument();
    expect(screen.getByText(/Turn it on in Studio settings, Features/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open Features' })).toHaveAttribute('href', '/admin/settings/features');
  });

  it('tells_everyone_else_the_feature_is_off_for_everyone', async () => {
    renderStudio({ plugins: [homePlugin, hidden.plugin], nav: { ...studentNav, off: ['hidden'] }, path: '/hidden' });

    expect(await screen.findByRole('heading', { name: 'This feature is turned off' })).toBeInTheDocument();
    expect(screen.getByText(/The AI Lab administrators can turn it on/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Open Features' })).not.toBeInTheDocument();
  });

  it('puts_the_help_contact_inside_the_refusal', async () => {
    server.use(serveApi('/api/admin/contact', { contact: 'ai-lab@example.edu, room 204' }));
    renderStudio({ plugins: [homePlugin, hidden.plugin], nav: studentNav, path: '/hidden' });

    expect(await screen.findByText(/Your REVA account does not include this area/)).toBeInTheDocument();
    expect(await screen.findAllByText('To reach the AI Lab administrators: ai-lab@example.edu, room 204')).toHaveLength(2);
  });
});
