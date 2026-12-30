import { useEffect, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import { getError, type Connection } from '../api/client';
import { ErrorBanner } from '../components/ErrorBanner';
import type { ErrorRecord } from '../types';

export function ErrorDetail({ connection }: { connection: Connection }) {
  const { errorId = '' } = useParams();
  const [error, setError] = useState<ErrorRecord | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    getError(connection, errorId)
      .then(setError)
      .catch((err: Error) => setFailure(err.message));
  }, [connection, errorId]);

  const code = 'bg-gray-100 p-3 rounded text-sm font-mono overflow-x-auto mb-6';
  return (
    <>
      <Link to="/" className="text-blue-600 hover:underline">
        ← All errors
      </Link>
      {failure && <ErrorBanner message={failure} />}
      {!failure && !error && <p>Loading…</p>}
      {error && (
        <article className="mt-4 bg-white rounded-lg shadow p-6">
          <h1 className="text-xl font-bold mb-2 break-words">{error.message}</h1>
          <p className="text-gray-600 mb-6">
            Seen {error.count} {error.count === 1 ? 'time' : 'times'}. First{' '}
            {new Date(error.first_seen_at).toLocaleString()}, last{' '}
            {new Date(error.last_seen_at).toLocaleString()}.
          </p>
          {error.stack && (
            <>
              <h2 className="font-medium mb-2">Stack trace</h2>
              <pre className={code}>{error.stack}</pre>
            </>
          )}
          {error.context && (
            <>
              <h2 className="font-medium mb-2">Context</h2>
              <pre className={code}>{JSON.stringify(error.context, null, 2)}</pre>
            </>
          )}
        </article>
      )}
    </>
  );
}
