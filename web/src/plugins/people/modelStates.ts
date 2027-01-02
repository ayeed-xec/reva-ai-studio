import type { ModelReview } from './api';

export const modelStateText: Record<ModelReview['state'], string> = {
  waiting: 'Waiting for you',
  copying: 'Copying the files',
  approved: 'Copied, turn it on',
  published: 'Shared',
  declined: 'Declined',
  withdrawn: 'Withdrawn',
  unpublished: 'Taken down',
};

export function needsAdmin(request: ModelReview) {
  return request.state === 'waiting' || request.state === 'approved';
}
