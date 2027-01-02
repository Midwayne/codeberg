import { useCallback, useEffect, useState } from 'react';

import { useProjectApi } from '@/features/projects/project-api';
import { loadCodebaseLearnings, studyCodebase, type CodebaseLearningsStatus } from './codebase-learnings';
import { errorMessage } from '@/shared/api/errors';

const POLL_MS = 5_000;

/** Loaded after each settings save, and polled while a study runs. */
export function useCodebaseLearnings(revision?: string) {
  const { fetch: api } = useProjectApi();
  const [status, setStatus] = useState<CodebaseLearningsStatus>();
  const [error, setError] = useState('');
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (revision === undefined) return;

    let active = true;
    loadCodebaseLearnings(api)
      .then((next) => active && (setStatus(next), setError('')))
      .catch((reason: unknown) => active && setError(errorMessage(reason)));

    return () => {
      active = false;
    };
  }, [api, revision, tick]);

  const studying = status?.status === 'studying';

  useEffect(() => {
    if (!studying) return;

    const timer = setTimeout(() => setTick((value) => value + 1), POLL_MS);

    return () => clearTimeout(timer);
  }, [studying, status]);

  const study = useCallback(async () => {
    try {
      setStatus(await studyCodebase(api));
      setError('');
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }, [api]);

  return { status, error, study };
}
