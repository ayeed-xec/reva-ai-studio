import type { ChatModel } from './api';

const NOISE = new Set(['reva', 'student', 'chat', 'instruct', 'hf', 'gguf']);

export const CLASS_MODEL = 'Class model';

export const tierName = { student: 'Student', researcher: 'Researcher' } as const;

export function modelName(id: string): string {
  const base = id.split('/').at(-1) ?? id;
  const words = base
    .split(/[-_\s]+/)
    .filter((word) => word !== '' && !NOISE.has(word.toLowerCase()));
  if (words.length === 0) {
    return CLASS_MODEL;
  }
  const name = words.join(' ');
  return name.charAt(0).toUpperCase() + name.slice(1);
}

export function modelLabel({ id, tier }: ChatModel): string {
  return `${modelName(id)} (${tierName[tier]})`;
}

export function answeredBy(id: string, student: boolean): string {
  const name = modelName(id);
  if (!student) {
    return name;
  }
  return name === CLASS_MODEL ? 'the class model' : `the class model, ${name}`;
}