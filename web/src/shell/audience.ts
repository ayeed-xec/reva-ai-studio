import { useWorkspace } from './workspace';

export type Audience = 'student' | 'staff' | 'researcher';

const staffRoles = new Set(['Admin', 'Faculty', 'Management']);

export function audienceOf(roles: readonly string[]): Audience {
  if (roles.some((role) => staffRoles.has(role))) {
    return 'staff';
  }
  return roles.includes('Researcher') ? 'researcher' : 'student';
}

export function useAudience(): Audience {
  return audienceOf(useWorkspace().person.roles);
}

export function useIsAdmin(): boolean {
  return useWorkspace().person.roles.includes('Admin');
}

export function deniedDetail(audience: Audience) {
  if (audience === 'student') {
    return 'Your REVA account does not include this area of the studio. If your course needs it, ask your faculty member or the AI Lab administrators to grant access.';
  }
  return 'Your role does not include this area of the studio. Ask the AI Lab administrators to change your role if your work needs it.';
}

export function featureOffDetail(admin: boolean) {
  return admin
    ? 'This feature is turned off for everyone. Turn it on in Studio settings, Features.'
    : 'This feature is turned off for everyone at the moment. The AI Lab administrators can turn it on in Studio settings, Features.';
}
