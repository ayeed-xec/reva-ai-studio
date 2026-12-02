const NOISE = new Set(['reva', 'student', 'chat', 'instruct', 'hf', 'gguf']);

export const CLASS_MODEL = 'Class model';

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
