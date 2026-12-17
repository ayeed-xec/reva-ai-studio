UPDATE roles
SET description = 'Uses AI chat with the class model and personal access keys for coding tools: no labs, notebooks, datasets or GPU time.'
WHERE key = 'inference_only'
  AND description = 'Uses AI chat with the class model and nothing else: no labs, notebooks, datasets or GPU time.';
