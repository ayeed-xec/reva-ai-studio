import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { r0AdminNav, r0FacultyNav, r0StudentNav } from '../../mocks/navigation';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

function areaTitles() {
  return within(screen.getByRole('main')).getAllByRole('region').map((region) => within(region).getByRole('heading').textContent);
}

describe('persona homes', () => {
  it('a_student_home_offers_chat_and_releases', async () => {
    renderStudio({ plugins, nav: r0StudentNav });

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' })).toBeInTheDocument();
    expect(screen.getByText('Student workspace')).toBeInTheDocument();
    expect(areaTitles()).toEqual(['AI', 'About']);
  });

  it('a_faculty_home_speaks_to_teaching', async () => {
    renderStudio({ plugins, nav: r0FacultyNav });

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Priya' })).toBeInTheDocument();
    expect(screen.getByText('Faculty workspace')).toBeInTheDocument();
    expect(screen.getByText(/your classes will use/)).toBeInTheDocument();
    expect(areaTitles()).toEqual(['AI', 'About']);
  });

  it('an_admin_home_adds_administration', async () => {
    renderStudio({ plugins, nav: r0AdminNav });

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Lakshmi' })).toBeInTheDocument();
    expect(screen.getByText('Admin workspace')).toBeInTheDocument();
    expect(areaTitles()).toEqual(['AI', 'Administration', 'About']);
    expect(within(screen.getByRole('main')).getByRole('link', { name: 'GPU monitoring' })).toBeInTheDocument();
  });
});
