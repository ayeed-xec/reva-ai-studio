import { useCallback, useEffect, useRef } from 'react';
import { stopWithNotebook, useSaveVersion } from '../api';
import { AUTO_NOTE } from '../versionLabels';
import { notebookText, type Story } from './format';
import type { StoryState } from './useStory';

export const CHECK_EVERY_MS = 60_000;
export const SAVE_EVERY_MS = 10 * 60_000;

export type SaveState = 'none' | 'unsaved' | 'saving' | 'saved' | 'failed';

export function useKeepOnServer(lab: string, story: Story, state: StoryState) {
  const { latest: latestRef, kept, progress } = state;
  const { mutate, isPending, isError } = useSaveVersion(lab);
  const sending = useRef(false);
  const failed = useRef(false);
  const tried = useRef(0);

  const keep = useCallback(
    (note: string) => {
      const work = latestRef.current;
      if (!work.unsaved || sending.current) {
        return;
      }
      sending.current = true;
      tried.current = Date.now();
      mutate(
        { note, notebook: notebookText(story, work), automatic: note === AUTO_NOTE },
        {
          onSuccess: () => {
            kept(work);
          },
          onSettled: (_, error) => {
            sending.current = false;
            failed.current = error !== null;
          },
        },
      );
    },
    [kept, latestRef, mutate, story],
  );

  useEffect(() => {
    tried.current = Date.now();
    const again = () => {
      if (failed.current) {
        keep(AUTO_NOTE);
      }
    };
    const timer = window.setInterval(() => {
      if (failed.current || Date.now() - tried.current >= SAVE_EVERY_MS) {
        keep(AUTO_NOTE);
      }
    }, CHECK_EVERY_MS);
    const leaving = (event: BeforeUnloadEvent) => {
      if (latestRef.current.unsaved) {
        keep(AUTO_NOTE);
        event.preventDefault();
      }
    };
    const shortcut = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 's') {
        event.preventDefault();
        keep('');
      }
    };
    window.addEventListener('online', again);
    window.addEventListener('beforeunload', leaving);
    window.addEventListener('keydown', shortcut);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('online', again);
      window.removeEventListener('beforeunload', leaving);
      window.removeEventListener('keydown', shortcut);
    };
  }, [keep, latestRef]);

  useEffect(
    () => () => {
      const work = latestRef.current;
      stopWithNotebook(lab, work.unsaved ? notebookText(story, work) : null).catch(() => undefined);
    },
    [lab, latestRef, story],
  );

  const worked = Object.keys(progress.sources).length > 0 || progress.own.length > 0;
  const status: SaveState = isPending
    ? 'saving'
    : progress.unsaved
      ? isError
        ? 'failed'
        : 'unsaved'
      : worked
        ? 'saved'
        : 'none';
  return { keep, status };
}
