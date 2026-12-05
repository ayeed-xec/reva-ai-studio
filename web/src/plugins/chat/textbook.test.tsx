import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { Answer } from './Answer';
import { hasMath, parseChart, parsePrediction, safeUrl } from './textbook';

vi.mock('mermaid', () => ({
  default: {
    initialize: vi.fn(),
    render: vi.fn((_id: string, source: string) =>
      source.includes('broken')
        ? Promise.reject(new Error('parse error'))
        : Promise.resolve({ svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><text>A to B</text></svg>' }),
    ),
  },
}));

const fence = '```';

const prediction = `${fence}prediction
{"question": "What happens to the period if the pendulum is twice as long?", "options": ["It doubles", "It grows by about 41%", "It stays the same"], "answer": 1, "explanation": "The period grows with the square root of the length."}
${fence}`;

describe('textbook rendering', () => {
  it('renders_inline_and_display_maths_with_mathml', () => {
    const { container } = render(<Answer text={'Energy is $E = mc^2$.\n\n$$\n\\int_0^1 x\\,dx = \\tfrac12\n$$'} complete />);

    expect(container.querySelectorAll('.katex math').length).toBe(2);
    expect(container.querySelector('.katex-display')).not.toBeNull();
  });

  it('highlights_code_and_offers_a_copy_button', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.assign(navigator, { clipboard: { writeText } });
    const { container } = render(<Answer text={`${fence}python\ndef area(r):\n    return 3.14 * r * r\n${fence}`} complete />);

    expect(container.querySelector('.hljs-keyword')?.textContent).toBe('def');
    await userEvent.click(screen.getByRole('button', { name: 'Copy the code' }));
    expect(writeText).toHaveBeenCalledWith('def area(r):\n    return 3.14 * r * r');
  });

  it('renders_tables_with_a_csv_download', () => {
    render(<Answer text={'| Load | Extension |\n| --- | --- |\n| 10 | 1.2 |'} complete />);

    expect(screen.getByRole('columnheader', { name: 'Load' })).toBeInTheDocument();
    expect(screen.getByRole('cell', { name: '1.2' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Download CSV' })).toBeInTheDocument();
  });

  it('renders_callouts_as_labelled_notes_with_markdown_inside', () => {
    render(<Answer text={`${fence}definition\nA **vector** has size and direction.\n${fence}`} complete />);

    const note = screen.getByRole('complementary', { name: 'Definition' });
    expect(within(note).getByText('vector').tagName).toBe('STRONG');
  });

  it('draws_mermaid_diagrams_only_when_the_answer_is_complete', async () => {
    const { rerender } = render(<Answer text={`${fence}mermaid\nflowchart LR; A-->B\n${fence}`} complete={false} />);
    expect(screen.queryByRole('img', { name: 'Diagram' })).toBeNull();

    rerender(<Answer text={`${fence}mermaid\nflowchart LR; A-->B\n${fence}`} complete />);

    expect(await screen.findByRole('button', { name: 'Download SVG' })).toBeInTheDocument();
    expect(within(screen.getByRole('img', { name: 'Diagram' })).getByText('A to B')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Download PNG' })).toBeInTheDocument();
  });

  it('shows_the_source_when_a_diagram_cannot_be_drawn', async () => {
    render(<Answer text={`${fence}mermaid\nbroken\n${fence}`} complete />);

    expect(await screen.findByText(/This diagram could not be drawn/)).toBeInTheDocument();
    expect(screen.getByText('broken')).toBeInTheDocument();
  });

  it('draws_a_chart_block_with_the_house_area_chart', () => {
    render(
      <Answer
        text={`${fence}chart\n{"title": "Cooling curve", "x": "minute", "series": [{"name": "Temperature", "points": [[0, 90], [5, 60], [10, 45]]}]}\n${fence}`}
        complete
      />,
    );

    expect(screen.getByText('Cooling curve')).toBeInTheDocument();
    expect(screen.getByRole('img', { name: /Cooling curve/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Download CSV' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Download SVG' })).toBeInTheDocument();
  });

  it('never_renders_raw_html_or_unsafe_links_or_remote_images', () => {
    const { container } = render(
      <Answer
        text={
          '<script>alert(1)</script><b onclick="x()">bold</b>\n\n[click](javascript:alert(1)) [data](data:text/html,hi) [site](https://reva.edu.in) ![tracker](https://evil.example/p.png)'
        }
        complete
      />,
    );

    expect(container.querySelector('script, b, img')).toBeNull();
    expect(screen.getByText('click').closest('a')).toBeNull();
    expect(screen.getByText('data').closest('a')).toBeNull();
    expect(screen.getByRole('link', { name: 'site' })).toHaveAttribute('rel', 'noopener noreferrer nofollow');
    expect(screen.getByText('[image: tracker]')).toBeInTheDocument();
  });

  it('allows_only_http_https_mailto_and_anchors', () => {
    expect(safeUrl('https://example.com')).toBe('https://example.com');
    expect(safeUrl('mailto:a@b.c')).toBe('mailto:a@b.c');
    expect(safeUrl('#part')).toBe('#part');
    expect(safeUrl(' JavaScript:alert(1)')).toBe('');
    expect(safeUrl('vbscript:x')).toBe('');
    expect(safeUrl('/relative')).toBe('');
  });

  it('notices_maths_only_when_it_is_there', () => {
    expect(hasMath('costs $5 and $')).toBe(false);
    expect(hasMath('where $x$ is')).toBe(true);
    expect(hasMath('$$\nx\n$$')).toBe(true);
  });

  it('refuses_malformed_chart_and_prediction_specs', () => {
    expect(parseChart('{"series": [{"name": "a", "points": [[0, 1]]}]}')).toBeUndefined();
    expect(parseChart('{"series": [{"name": "a", "points": [[0, "x"], [1, 2]]}]}')).toBeUndefined();
    expect(parseChart('not json')).toBeUndefined();
    expect(parsePrediction('{"question": "q", "options": ["a", "b"], "answer": 2}')).toBeUndefined();
    expect(parsePrediction('{"question": "q", "options": ["a"], "answer": 0}')).toBeUndefined();
  });
});

describe('prediction block', () => {
  it('hides_the_answer_while_streaming_and_until_the_student_commits', () => {
    const { rerender } = render(<Answer text={prediction} complete={false} />);
    expect(screen.getByText('Preparing a prediction question')).toBeInTheDocument();
    expect(screen.queryByText(/41%/)).toBeNull();

    rerender(<Answer text={prediction} complete />);

    expect(screen.queryByText(/square root/)).toBeNull();
    expect(screen.queryByText(/Answer:/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Commit and show the answer' })).toBeDisabled();
  });

  it('is_operable_from_the_keyboard_and_reveals_the_answer_after_commit', async () => {
    const user = userEvent.setup();
    render(<Answer text={prediction} complete />);

    await user.tab();
    expect(screen.getByRole('radio', { name: 'It doubles' })).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('radio', { name: 'It grows by about 41%' })).toBeChecked();
    await user.tab();
    expect(screen.getByRole('slider')).toHaveFocus();
    fireEvent.change(screen.getByRole('slider'), { target: { value: '60' } });
    expect(screen.getByRole('slider')).toHaveAttribute('aria-valuetext', '60%');
    await user.tab();
    await user.keyboard('Longer string, slower swing');
    await user.tab();
    expect(screen.getByRole('button', { name: 'Commit and show the answer' })).toHaveFocus();
    await user.keyboard('{Enter}');

    const result = screen.getByRole('status');
    expect(within(result).getByText('Answer: It grows by about 41%')).toBeInTheDocument();
    expect(within(result).getByText(/Your prediction was right. You were 60% sure./)).toBeInTheDocument();
    expect(within(result).getByText(/square root/)).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'It doubles' })).toBeDisabled();
  });

  it('accepts_i_dont_know_without_a_confidence', async () => {
    const user = userEvent.setup();
    render(<Answer text={prediction} complete />);

    await user.click(screen.getByRole('radio', { name: "I don't know" }));
    expect(screen.getByRole('slider')).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Commit and show the answer' }));

    expect(screen.getByText(/You said you did not know/)).toBeInTheDocument();
  });
});
