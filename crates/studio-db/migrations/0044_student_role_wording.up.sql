UPDATE roles
SET description = 'Learns: opens labs, submits work and fine-tunes models in the class pool during lab windows.',
    updated_at = now()
WHERE key = 'student'
  AND builtin
  AND description = 'Learns: opens labs, submits work and books student GPU time.';
