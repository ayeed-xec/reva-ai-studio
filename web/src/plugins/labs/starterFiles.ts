function notebookWith(answer: string) {
  const notebook = {
    cells: [
      {
        cell_type: 'markdown',
        metadata: {},
        source: ['# Lab title\n', '\n', 'Write the task for your students here. Each question gets one code cell.'],
      },
      {
        cell_type: 'code',
        execution_count: null,
        metadata: {},
        outputs: [],
        source: [answer],
      },
    ],
    metadata: { kernelspec: { display_name: 'Python 3', language: 'python', name: 'python3' } },
    nbformat: 4,
    nbformat_minor: 5,
  };
  return JSON.stringify(notebook, null, 1);
}

const checks = [
  'def check_answer(points=2):',
  '    assert answer == 42, f"answer should be 42 but is {answer}"',
  '',
  'def check_answer_is_a_number(points=1):',
  '    assert isinstance(answer, int), "answer should be a whole number"',
  '',
].join('\n');

const notebookText = notebookWith('answer = None');

export function starterBundle() {
  return [
    new File([notebookText], 'notebook.ipynb'),
    new File([checks], 'checks.py'),
    new File([notebookWith('answer = 42')], 'solution.ipynb'),
  ];
}

function dataLink(type: string, text: string) {
  return `data:${type};charset=utf-8,${encodeURIComponent(text)}`;
}

export const starterFiles = [
  {
    name: 'notebook.ipynb',
    label: 'Download starter notebook',
    href: dataLink('application/x-ipynb+json', notebookText),
  },
  { name: 'checks.py', label: 'Download example checks.py', href: dataLink('text/x-python', checks) },
] as const;
