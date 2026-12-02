import { randomUUID } from 'node:crypto';

export function sampleEventData(type: string): Readonly<Record<string, unknown>> {
  switch (type) {
    case 'labs.lab_published':
      return { lab_id: randomUUID(), version: 2, title: 'Attention from scratch' };
    case 'grading.submission_graded':
      return { submission_id: randomUUID(), lab_id: randomUUID(), student_id: randomUUID(), score: 8.5, max_score: 10 };
    default:
      return {};
  }
}
