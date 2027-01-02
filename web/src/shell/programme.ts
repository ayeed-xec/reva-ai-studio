export type Subject = 'ml' | 'dl' | 'nlp' | 'genai' | 'agents' | 'data';

export const subjects: readonly { value: Subject; label: string }[] = [
  { value: 'ml', label: 'Machine learning' },
  { value: 'dl', label: 'Deep learning' },
  { value: 'nlp', label: 'Language and speech' },
  { value: 'genai', label: 'Generative AI' },
  { value: 'agents', label: 'AI agents' },
  { value: 'data', label: 'Data' },
];

export interface Topic {
  topic: string;
  subject: Subject;
  gpu: boolean;
}

const topics: Partial<Record<string, Topic>> = {
  C01: { topic: 'Predict industrial equipment failures', subject: 'ml', gpu: false },
  C02: { topic: 'Spam message detection', subject: 'ml', gpu: false },
  C03: { topic: 'Classify apparel inventory images', subject: 'ml', gpu: false },
  C04: { topic: 'Recognise spoken commands', subject: 'ml', gpu: false },
  C05: { topic: 'Predict bike rental demand', subject: 'ml', gpu: false },
  C06: { topic: 'Predict review length from opening words', subject: 'ml', gpu: false },
  C07: { topic: 'Estimate image brightness', subject: 'ml', gpu: false },
  C08: { topic: 'Estimate clip amplitude', subject: 'ml', gpu: false },
  C09: { topic: 'Discover retail customer segments', subject: 'ml', gpu: false },
  C10: { topic: 'Group movie reviews', subject: 'ml', gpu: false },
  C11: { topic: 'Group apparel by visual similarity', subject: 'ml', gpu: false },
  C12: { topic: 'Group similar sound clips', subject: 'ml', gpu: false },
  C13: { topic: 'Forecast hourly bike rentals', subject: 'ml', gpu: false },
  C14: { topic: 'Predict next word', subject: 'ml', gpu: false },
  C15: { topic: 'Predict next image column', subject: 'ml', gpu: false },
  C16: { topic: 'Predict next audio frame energy', subject: 'ml', gpu: false },
  C17: { topic: 'Flag unusual rental patterns', subject: 'ml', gpu: false },
  C18: { topic: 'Detect unusual messages', subject: 'ml', gpu: false },
  C19: { topic: 'Flag unusual product images', subject: 'ml', gpu: false },
  C20: { topic: 'Detect unusual sounds', subject: 'ml', gpu: false },
  G01: { topic: 'Manufacturing surface defect recognition', subject: 'dl', gpu: true },
  G02: { topic: 'Food category recognition for retail', subject: 'dl', gpu: true },
  G03: { topic: 'Crop leaf disease recognition', subject: 'dl', gpu: true },
  G04: { topic: 'Warehouse inventory object recognition', subject: 'dl', gpu: true },
  G05: { topic: 'Industrial defect mask interpretation', subject: 'dl', gpu: true },
  G06: { topic: 'Visual product search for e-commerce', subject: 'dl', gpu: true },
  G07: { topic: 'Electricity demand forecasting', subject: 'dl', gpu: false },
  G08: { topic: 'Customer feedback sentiment', subject: 'dl', gpu: false },
  G09: { topic: 'Customer feedback transformer sentiment', subject: 'nlp', gpu: false },
  G10: { topic: 'Business document entity extraction', subject: 'nlp', gpu: false },
  G11: { topic: 'Speech recognition', subject: 'nlp', gpu: true },
  G12: { topic: 'Industrial machine acoustic monitoring', subject: 'nlp', gpu: true },
  G13: { topic: 'Banking service request categorisation', subject: 'genai', gpu: true },
  G14: { topic: 'Few-shot banking helpdesk categorisation', subject: 'genai', gpu: true },
  G15: { topic: 'Business form structured extraction', subject: 'genai', gpu: true },
  G16: { topic: 'Executive meeting summary', subject: 'genai', gpu: true },
  G17: { topic: 'Prompt robustness', subject: 'genai', gpu: true },
  G18: { topic: 'Answer grounded questions', subject: 'genai', gpu: true },
  G19: { topic: 'Product catalogue description generation', subject: 'genai', gpu: true },
  G20: { topic: 'Accessible image descriptions', subject: 'genai', gpu: false },
  G21: { topic: 'Semantic search', subject: 'agents', gpu: true },
  G22: { topic: 'Grounded RAG question answering', subject: 'agents', gpu: true },
  G23: { topic: 'Compare retrieval methods', subject: 'agents', gpu: true },
  G24: { topic: 'Read-only campus FAQ assistant', subject: 'agents', gpu: true },
  G25: { topic: 'Calculation assistant', subject: 'agents', gpu: true },
  G26: { topic: 'Inference service benchmarking', subject: 'genai', gpu: true },
  D01: { topic: 'Retail data quality and feature engineering', subject: 'data', gpu: false },
  D02: { topic: 'Large-scale sales aggregation', subject: 'data', gpu: false },
  D03: { topic: 'Image preprocessing for industrial inspection', subject: 'data', gpu: false },
};

const coreCourse: readonly string[] = ['C05', 'C01', 'C02', 'C09', 'G06', 'G03', 'G07', 'G09', 'G11', 'G21', 'G22', 'G25'];

interface Placed {
  slug: string;
  due_at: string;
}

export function topicOf(slug: string): Topic | undefined {
  return topics[slug];
}

export function courseNumber(slug: string) {
  const at = coreCourse.indexOf(slug);
  return at === -1 ? null : at + 1;
}

function place(slug: string) {
  const at = coreCourse.indexOf(slug);
  return at === -1 ? coreCourse.length : at;
}

const day = (at: string) => new Date(at).toDateString();

export function courseOrder(one: Placed, other: Placed) {
  if (day(one.due_at) !== day(other.due_at)) {
    return Date.parse(one.due_at) - Date.parse(other.due_at);
  }
  return place(one.slug) - place(other.slug) || one.slug.localeCompare(other.slug);
}
