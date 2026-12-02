import { describe, expect, it } from 'vitest';
import { initials } from './persona';

describe('initials', () => {
  it('takes_first_letters_of_first_and_last_names', () => {
    expect(initials('Aarav Kumar Sharma')).toBe('AS');
  });

  it('uses_one_letter_for_a_single_name', () => {
    expect(initials('  priya ')).toBe('P');
  });
});
