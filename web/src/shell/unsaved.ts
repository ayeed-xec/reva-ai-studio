import { useEffect, useId } from 'react';
import { create } from 'zustand';

interface UnsavedState {
  forms: ReadonlySet<string>;
  mark: (id: string, edited: boolean) => void;
}

export const useUnsavedForms = create<UnsavedState>()((set) => ({
  forms: new Set(),
  mark: (id, edited) => {
    set((state) => {
      if (state.forms.has(id) === edited) {
        return state;
      }
      const forms = new Set(state.forms);
      if (edited) {
        forms.add(id);
      } else {
        forms.delete(id);
      }
      return { forms };
    });
  },
}));

export function useUnsaved(edited: boolean) {
  const id = useId();
  const mark = useUnsavedForms((state) => state.mark);
  useEffect(() => {
    mark(id, edited);
    return () => {
      mark(id, false);
    };
  }, [edited, id, mark]);
}
