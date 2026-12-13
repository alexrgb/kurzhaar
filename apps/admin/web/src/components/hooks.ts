'use client';
import { useCallback, useEffect, useState } from 'react';
import { Unauthorized } from '../lib/api.ts';

export type Load<T> = { state: 'loading' } | { state: 'failed'; message: string } | { state: 'ready'; value: T };

/** A list loaded once and again on demand; a lost session is passed to `onSignedOut`. */
export function useLoad<T>(load: () => Promise<T>, onSignedOut: () => void, deps: readonly unknown[] = []): [Load<T>, () => void] {
  const [value, setValue] = useState<Load<T>>({ state: 'loading' });
  const [n, setN] = useState(0);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const run = useCallback(load, [n, ...deps]);
  useEffect(() => {
    let live = true;
    run().then(
      (v) => live && setValue({ state: 'ready', value: v }),
      (e) => {
        if (!live) return;
        if (e instanceof Unauthorized) return onSignedOut();
        setValue({ state: 'failed', message: e instanceof Error ? e.message : 'The list cannot be loaded.' });
      },
    );
    return () => { live = false; };
  }, [run, onSignedOut]);
  return [value, () => setN((x) => x + 1)];
}

/** Runs a change; shows what went wrong; calls `done` when it worked. */
export function useAction(onSignedOut: () => void): { busy: boolean; error: string | undefined; run: (f: () => Promise<unknown>, done?: () => void) => Promise<void>; clear: () => void } {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  return {
    busy,
    error,
    clear: () => setError(undefined),
    async run(f, done) {
      setBusy(true);
      setError(undefined);
      try {
        await f();
        done?.();
      } catch (e) {
        if (e instanceof Unauthorized) return onSignedOut();
        setError(e instanceof Error ? e.message : 'The change failed.');
      } finally {
        setBusy(false);
      }
    },
  };
}
