import { describe, expect, it } from 'vitest';
import { joinCommand, splitCommand } from './command';

describe('splitting a command', () => {
  it('keeps_quoted_words_together', () => {
    expect(splitCommand('bash -c "pip install -e . && python train.py"').words).toEqual([
      'bash',
      '-c',
      'pip install -e . && python train.py',
    ]);
    expect(splitCommand(`python train.py --name='my run' --note ""`).words).toEqual([
      'python',
      'train.py',
      '--name=my run',
      '--note',
      '',
    ]);
  });

  it('reads_a_backslash_the_way_a_shell_does', () => {
    expect(splitCommand(String.raw`echo my\ run "a\"b" "a\d" '\d'`).words).toEqual([
      'echo',
      'my run',
      'a"b',
      String.raw`a\d`,
      String.raw`\d`,
    ]);
  });

  it('names_a_quote_that_is_not_closed', () => {
    expect(splitCommand('bash -c "python train.py').problem).toBe('A quote is not closed. Add the missing ".');
  });

  it('writes_a_command_that_splits_back_to_the_same_words', () => {
    const words = ['bash', '-c', `echo "it's" && python train.py`, '', '--lr=0.1'];
    expect(splitCommand(joinCommand(words)).words).toEqual(words);
  });
});
