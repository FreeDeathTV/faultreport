import { useEffect, useState } from 'react';
import { listErrors, type Connection } from '../api/client';
import { ErrorBanner } from '../components/ErrorBanner';
import { ErrorList } from '../components/ErrorList';
import type { ErrorSummary } from '../types';

export function Dashboard({ connection }: { connection: Connection }) {
  const [errors, setErrors] = useState<ErrorSummary[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    listErrors(connection)
      .then(setErrors)
      .catch((err: Error) => setFailure(err.message));
  }, [connection]);

  return (
    <>
      <h1 className="text-2xl font-bold mb-6">Recent errors</h1>
      {failure && <ErrorBanner message={failure} />}
      {!failure && !errors && <p>Loading…</p>}
      {errors?.length === 0 && <p>No errors reported yet.</p>}
      {errors && errors.length > 0 && <ErrorList errors={errors} />}
    </>
  );
}
