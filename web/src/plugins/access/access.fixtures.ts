import { http, HttpResponse, type HttpHandler } from 'msw';
import type { ShellNav } from '../../api/client';
import { r0AdminNav } from '../../mocks/navigation';
import type {
  AccessAssignment,
  AccessCataloguePermission,
  AccessChange,
  AccessPersonRoles,
  AccessRole,
  AccessRoleDraft,
} from './api';

export const asha = { id: '0190c4a2-1111-7000-8000-000000000001', display_name: 'Asha Rao' };
export const ravi = { id: '0190c4a2-2222-7000-8000-000000000002', display_name: 'Ravi Kumar' };
export const batch3 = { id: '0190c4a2-3333-7000-8000-000000000003', name: 'Batch 3' };

const adminRoleId = '0190c4a2-4444-7000-8000-000000000004';
const assistantTemplateId = '0190c4a2-5555-7000-8000-000000000005';
const catalogueKeys = [
  'shell.navigate',
  'chat.use',
  'labs.open',
  'labs.author',
  'labs.publish',
  'grading.review',
  'grading.release',
  'people.view_roster',
  'admin.configure',
  'roles.view',
  'roles.manage',
  'clusterops.read',
  'clusterops.write',
  'clusterops.high_risk',
];
const scopable = new Set(['labs.publish', 'grading.review', 'grading.release', 'people.view_roster']);

export const catalogue: AccessCataloguePermission[] = catalogueKeys.map((key) => ({
  key,
  scopable: scopable.has(key),
}));

export const accessNav: ShellNav = {
  ...r0AdminNav,
  person: { display_name: asha.display_name, roles: ['Admin'] },
  sections: r0AdminNav.sections.map((section) =>
    section.title === 'Administration'
      ? { ...section, entries: [...section.entries, { plugin: 'access', path: '/admin/access', label: 'Roles and access' }] }
      : section,
  ),
};

function adminRole(): AccessRole {
  return {
    id: adminRoleId,
    key: 'admin',
    name: 'Admin',
    description: 'Runs the studio.',
    scope: 'global',
    builtin: true,
    permissions: catalogueKeys,
    holders: 1,
  };
}

function teachingAssistant(): AccessRole {
  return {
    id: assistantTemplateId,
    key: 'teaching_assistant',
    name: 'Teaching assistant',
    description: 'Helps grade one batch.',
    scope: 'batch',
    builtin: true,
    permissions: ['grading.review', 'people.view_roster'],
    holders: 0,
  };
}

export interface Studio {
  roles: AccessRole[];
  people: AccessPersonRoles[];
  changes: AccessChange[];
  handlers: HttpHandler[];
}

export function studio(): Studio {
  const roles = [adminRole(), teachingAssistant()];
  const adminAssignment: AccessAssignment = {
    id: '0190c4a2-6666-7000-8000-000000000006',
    person: asha,
    role: { id: adminRoleId, key: 'admin', name: 'Admin' },
    scope: null,
    source: 'directory',
    granted_by: null,
    expires_at: null,
    created_at: '2026-12-01T09:00:00Z',
  };
  const people: AccessPersonRoles[] = [
    { ...asha, assignments: [adminAssignment] },
    { ...ravi, assignments: [] },
  ];
  const changes: AccessChange[] = [];
  let issued = 0;
  const nextId = () => `0190c4a2-9999-7000-8000-${String((issued += 1)).padStart(12, '0')}`;

  const handlers = [
    http.get('*/api/access/roles', () => HttpResponse.json({ roles })),
    http.get('*/api/access/catalogue', () => HttpResponse.json({ permissions: catalogue })),
    http.get('*/api/access/assignments', () => HttpResponse.json({ people })),
    http.get('*/api/access/history', () => HttpResponse.json({ changes: [...changes].reverse(), next_before: null })),
    http.get('*/api/people/cohorts', () =>
      HttpResponse.json({
        cohorts: [{ ...batch3, programme: 'CSE AIML', year_of_study: 3, enrolled: 40, faculty: [] }],
      }),
    ),
    http.get('*/api/labs/labs', () => HttpResponse.json({ labs: [] })),
    http.post('*/api/access/roles', async ({ request }) => {
      const draft = (await request.json()) as AccessRoleDraft;
      const role: AccessRole = { ...draft, id: nextId(), key: 'lab_assistant', builtin: false, holders: 0 };
      roles.push(role);
      changes.push({
        id: nextId(),
        at: '2026-12-02T14:00:00Z',
        actor: asha,
        request_id: 'request-1',
        action: 'role_created',
        role_id: role.id,
        role_name: role.name,
        person: null,
        scope: null,
        detail: { permissions: role.permissions },
      });
      return HttpResponse.json(role, { status: 201 });
    }),
    http.post('*/api/access/assignments', async ({ request }) => {
      const body = (await request.json()) as {
        user: string;
        role: string;
        scope: AccessAssignment['scope'];
        expires_at: string | null;
      };
      const role = roles.find((candidate) => candidate.id === body.role);
      const person = people.find((candidate) => candidate.id === body.user);
      if (role === undefined || person === undefined) {
        return HttpResponse.json({ code: 'role_not_found', message: 'That role no longer exists. Reload the page.' }, { status: 404 });
      }
      const assignment: AccessAssignment = {
        id: nextId(),
        person: { id: person.id, display_name: person.display_name },
        role: { id: role.id, key: role.key, name: role.name },
        scope: body.scope,
        source: 'admin',
        granted_by: asha,
        expires_at: body.expires_at,
        created_at: '2026-12-02T14:05:00Z',
      };
      person.assignments.push(assignment);
      changes.push({
        id: nextId(),
        at: '2026-12-02T14:05:00Z',
        actor: asha,
        request_id: 'request-2',
        action: 'assigned',
        role_id: role.id,
        role_name: role.name,
        person: assignment.person,
        scope: body.scope,
        detail: { source: 'admin', expires_at: body.expires_at },
      });
      return HttpResponse.json(assignment, { status: 201 });
    }),
  ];
  return { roles, people, changes, handlers };
}
