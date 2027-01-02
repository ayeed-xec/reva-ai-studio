const topicNames: Readonly<Record<string, string>> = {
  'booking.confirmed': 'GPU booking confirmed',
  'datasets.ready': 'Dataset ready to use',
  'datasets.storage_decided': 'Dataset storage request answered',
  'finetune.run_finished': 'Fine-tune run finished',
  'gateway.budget_warning': 'Class model allowance running low',
  'grading.released': 'Grade released',
  'decisions.batch_join_added': 'Added to a batch',
  'decisions.batch_join_declined': 'Batch request declined',
  'decisions.block_created': 'GPU booked for a class',
  'decisions.practice_approved': 'Practice time approved',
  'decisions.practice_declined': 'Practice time declined',
  'decisions.seat_given_away': 'Seat given to someone else',
  'decisions.turn_soon': 'Your GPU turn starts soon',
  'decisions.mentor_message': 'Message from your mentor',
  'decisions.turn_moved': 'Your GPU turn moved',
  'decisions.turn_stranded': 'Your GPU turn lost its GPU',
  'models.request_decided': 'Model request answered',
  'notifications.test': 'Test message',
  'people.request_decided': 'Access request answered',
  'teaching.due_soon': 'Lab due soon',
  'teaching.grades_released': 'Grades released for a lab',
  'teaching.new_lab': 'New lab published',
};

export function topicName(topic: string) {
  const known = topicNames[topic];
  if (known !== undefined) {
    return known;
  }
  const words = (topic.split('.').at(-1) ?? topic).replaceAll('_', ' ');
  return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}

export function TopicName({ topic }: { topic: string }) {
  return (
    <span className="flex flex-col gap-0.5">
      <span className="font-medium text-ink">{topicName(topic)}</span>
      <span className="font-mono text-xs text-muted">{topic}</span>
    </span>
  );
}

const placeOfTopic: Readonly<Record<string, { path: string; label: string }>> = {
  'booking.confirmed': { path: '/research', label: 'Open my bookings' },
  'datasets.ready': { path: '/datasets', label: 'Open datasets' },
  'datasets.storage_decided': { path: '/datasets', label: 'Open datasets' },
  'finetune.run_finished': { path: '/finetune', label: 'Open my runs' },
  'gateway.budget_warning': { path: '/usage', label: 'See my usage' },
  'grading.released': { path: '/grading', label: 'See my grade' },
  'decisions.practice_approved': { path: '/planner/practice', label: 'See my requests' },
  'decisions.practice_declined': { path: '/planner/practice', label: 'See my requests' },
  'models.request_decided': { path: '/my-models', label: 'Open my models' },
  'teaching.due_soon': { path: '/labs', label: 'Open my labs' },
  'teaching.grades_released': { path: '/grading', label: 'See my grades' },
  'teaching.new_lab': { path: '/labs', label: 'Open my labs' },
};

export function placeOf(topic: string) {
  return placeOfTopic[topic];
}
