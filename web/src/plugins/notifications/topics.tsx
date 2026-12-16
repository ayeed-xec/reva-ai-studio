const topicNames: Readonly<Record<string, string>> = {
  'booking.confirmed': 'GPU booking confirmed',
  'datasets.ready': 'Dataset ready to use',
  'datasets.storage_decided': 'Dataset storage request answered',
  'finetune.run_finished': 'Fine-tune run finished',
  'gateway.budget_warning': 'Class model allowance running low',
  'grading.released': 'Grade released',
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
    <span className="flex flex-col">
      <span>{topicName(topic)}</span>
      <span className="font-mono text-xs text-muted">{topic}</span>
    </span>
  );
}
