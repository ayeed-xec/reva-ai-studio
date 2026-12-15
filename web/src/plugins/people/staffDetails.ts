import type { StaffDetails } from './api';

export interface StaffDetailsProblems {
  employee_id?: string;
  department?: string;
  phone?: string;
}

const employeeIdShape = /^[A-Za-z0-9][A-Za-z0-9/-]{0,31}$/;
const phoneShape = /^\+?[0-9][0-9 -]*$/;

export function checkStaffDetails(details: StaffDetails): StaffDetailsProblems {
  const problems: StaffDetailsProblems = {};
  const employeeId = details.employee_id?.trim() ?? '';
  const department = details.department?.trim() ?? '';
  const phone = details.phone?.trim() ?? '';
  if (employeeId !== '' && !employeeIdShape.test(employeeId)) {
    problems.employee_id = 'Use letters, numbers, - and / only, up to 32 characters.';
  }
  if (department.length > 100) {
    problems.department = 'Keep the department name to 100 characters.';
  }
  const digits = phone.replace(/\D/g, '').length;
  if (phone !== '' && (!phoneShape.test(phone) || digits < 6 || digits > 15)) {
    problems.phone = 'Use 6 to 15 digits. You may start with + and use spaces or -.';
  }
  return problems;
}
