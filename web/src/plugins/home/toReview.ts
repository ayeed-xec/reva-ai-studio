interface Submitted {
  released_at: string | null;
  students: number;
  waiting: number;
}

export function toReview({ released_at, students, waiting }: Submitted): number {
  return released_at === null ? students : waiting;
}
