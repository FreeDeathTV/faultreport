import { useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { listErrors, type Connection } from '../api/client';
import { ErrorBanner } from '../components/ErrorBanner';
import { ErrorList } from '../components/ErrorList';
import type { ErrorSummary, Status } from '../types';

const REFRESH_MS = 15_000;
const TABS: { status: Status; label: string }[] = [
  { status: 'active', label: 'Active' },
  { status: 'resolved', label: 'Resolved' },
];

export function Dashboard({ connection }: { connection: Connection }) {
  const [status, setStatus] = useState<Status>('active');
  const [errors, setErrors] = useState<ErrorSummary[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    async function load() {
      try {
        const found = await listErrors(connection, status);
        if (!current) return;
        setErrors(found);
        setFailure(null);
      } catch (err) {
        if (current) setFailure((err as Error).message);
      }
    }
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, [connection, status]);

  function show(next: Status) {
    if (next === status) return;
    setErrors(null);
    setStatus(next);
  }

  return (
    <>
      <div className="flex justify-between items-center mb-6">
        <h1 className="text-2xl font-bold">Errors</h1>
        <div className="flex rounded border border-gray-300 overflow-hidden">
          {TABS.map((tab) => (
            <button
              key={tab.status}
              aria-pressed={tab.status === status}
              onClick={() => show(tab.status)}
              className={`px-4 py-1.5 ${tab.status === status ? 'bg-blue-600 text-white' : 'bg-white hover:bg-gray-50'}`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>
      {failure && <ErrorBanner message={failure} />}
      {!failure && !errors && <p>Loading…</p>}
      {errors?.length === 0 && status === 'active' && (
        <p>
          No active errors. If you haven’t connected an app yet,{' '}
          <Link to="/setup" className="text-blue-600 hover:underline">
            set one up
          </Link>
          .
        </p>
      )}
      {errors?.length === 0 && status === 'resolved' && <p>Nothing resolved yet.</p>}
      {errors && errors.length > 0 && <ErrorList errors={errors} />}
    </>
  );
}
