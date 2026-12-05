import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type UsageSource = Schemas['UsageSource'];
export type UsageSlice = Schemas['UsageSlice'];
export type UsagePoint = Schemas['UsagePoint'];
export type UsageReport = Schemas['UsageReport'];
export type UsageTotals = Schemas['UsageTotals'];
export type UsageRequest = Schemas['UsageRequest'];
export type BudgetStatus = Schemas['BudgetStatus'];
export type BudgetPeriod = Schemas['BudgetPeriod'];
export type BudgetMeasure = Schemas['BudgetMeasure'];
export type BudgetTarget = Schemas['BudgetTarget'];
export type TokenBudget = Schemas['TokenBudget'];
export type TokenBudgetRequest = Schemas['TokenBudgetRequest'];
export type BudgetChange = Schemas['BudgetChange'];
export type Bucket = UsageReport['bucket'];

export interface UsageFilters {
  from?: string;
  to?: string;
  bucket: Bucket;
  source?: UsageSource;
  role?: string;
  batch?: string;
}

export const sources: readonly UsageSource[] = ['chat', 'playground', 'lab', 'api_key', 'embeddings'];

export const sourceLabels: Record<UsageSource, string> = {
  chat: 'Chat',
  playground: 'Playground',
  lab: 'Lab notebooks',
  api_key: 'Access keys',
  embeddings: 'Embeddings',
};

export const periodLabels: Record<BudgetPeriod, string> = { day: 'Daily', month: 'Monthly' };

export const measureLabels: Record<BudgetMeasure, string> = {
  input: 'Input tokens',
  output: 'Output tokens',
  total: 'Input and output tokens',
};

export const roles = ['student', 'researcher', 'faculty', 'admin'] as const;

export const roleLabels: Record<string, string> = {
  student: 'Students',
  researcher: 'Researchers',
  faculty: 'Faculty',
  admin: 'Administrators',
  unknown: 'Unknown',
};

export const myUsageQuery = queryOptions({
  queryKey: ['gateway', 'usage', 'me'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/usage/me')),
  refetchInterval: 60 * 1000,
});

export function usageReportQuery(filters: UsageFilters) {
  return queryOptions({
    queryKey: ['gateway', 'usage', 'report', filters],
    queryFn: () => answerOf(studioApi.GET('/api/gateway/usage/report', { params: { query: filters } })),
  });
}

export function personUsageQuery(user: string, filters: UsageFilters) {
  return queryOptions({
    queryKey: ['gateway', 'usage', 'person', user, filters],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/gateway/usage/people/{user}', {
          params: { path: { user }, query: filters },
        }),
      ),
  });
}

export async function exportUsage(filters: UsageFilters): Promise<string> {
  const { data, error, response } = await studioApi.GET('/api/gateway/usage/export', {
    params: { query: filters },
    parseAs: 'text',
  });
  if (!response.ok || data === undefined) {
    throw refusal(response, error);
  }
  return data;
}

export const budgetBookQuery = queryOptions({
  queryKey: ['gateway', 'budgets'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/budgets')),
});

export const batchesQuery = queryOptions({
  queryKey: ['gateway', 'batches'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/cohorts'))).cohorts,
});

export function saveBudget(budget: TokenBudgetRequest) {
  return answerOf(studioApi.PUT('/api/gateway/budgets', { body: budget }));
}

export function removeBudget(id: string) {
  return completed(studioApi.DELETE('/api/gateway/budgets/{id}', { params: { path: { id } } }));
}

export function topUp(user: string, period: BudgetPeriod, tokens: number, reason: string) {
  return answerOf(
    studioApi.POST('/api/gateway/budgets/people/{user}/top-up', {
      params: { path: { user } },
      body: { period, tokens, reason },
    }),
  );
}

export function lift(user: string, period: BudgetPeriod, lifted: boolean, reason: string) {
  return answerOf(
    studioApi.POST('/api/gateway/budgets/people/{user}/lift', {
      params: { path: { user } },
      body: { period, lifted, reason },
    }),
  );
}

const grouping = new Intl.NumberFormat('en-IN');

export function tokens(count: number): string {
  return grouping.format(count);
}

function compact(value: number, unit: string): string {
  const rounded = value.toFixed(1);
  return `${rounded.endsWith('.0') ? rounded.slice(0, -2) : rounded} ${unit}`;
}

export function shortTokens(count: number): string {
  if (count >= 10_000_000) {
    return compact(count / 10_000_000, 'Cr');
  }
  if (count >= 100_000) {
    return compact(count / 100_000, 'L');
  }
  if (count >= 1000) {
    return compact(count / 1000, 'K');
  }
  return String(Math.round(count));
}

export function resetsAt(at: string): string {
  return new Date(at).toLocaleString('en-IN', {
    timeZone: 'Asia/Kolkata',
    dateStyle: 'medium',
    timeStyle: 'short',
  });
}

export function dayOffset(days: number, from: Date = new Date()): string {
  const shifted = new Date(from.getTime() + days * 24 * 60 * 60 * 1000);
  return shifted.toLocaleDateString('en-CA', { timeZone: 'Asia/Kolkata' });
}
