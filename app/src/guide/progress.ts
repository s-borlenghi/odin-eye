/** How far the reader is. Only this computer knows it. */

const KEY = 'guide';

export type Progress = { lesson: string; done: string[]; withAi: boolean };

/** Reads what was stored. Anything that is damaged is left out. */
export function parseProgress(stored: string | null, first: string): Progress {
  let found: Partial<Record<keyof Progress, unknown>> = {};
  try { found = (JSON.parse(stored ?? '{}') ?? {}) as typeof found; } catch { /* start again */ }
  const { lesson, done, withAi } = found;
  return {
    lesson: typeof lesson === 'string' ? lesson : first,
    done: Array.isArray(done) ? done.filter((id) => typeof id === 'string') : [],
    withAi: withAi === true,
  };
}

export const readProgress = (first: string) => parseProgress(localStorage.getItem(KEY), first);
export const storeProgress = (progress: Progress) => (
  localStorage.setItem(KEY, JSON.stringify(progress))
);

/** The guide opens this lesson the next time that it is shown. */
export const chooseLesson = (lesson: string) => storeProgress({ ...readProgress(lesson), lesson });
