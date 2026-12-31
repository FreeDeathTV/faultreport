import { useState, type FormEvent } from 'react';
import { getProject, type Connection } from '../api/client';
import { ErrorBanner } from '../components/ErrorBanner';

export function Connect({ onConnect }: { onConnect: (connection: Connection) => void }) {
  const [projectId, setProjectId] = useState('');
  const [apiKey, setApiKey] = useState('');
  const [failure, setFailure] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const connection = { projectId: projectId.trim(), apiKey: apiKey.trim() };
    setChecking(true);
    setFailure(null);
    try {
      await getProject(connection);
      onConnect(connection);
    } catch (err) {
      setFailure((err as Error).message);
      setChecking(false);
    }
  }

  const field = 'mt-1 mb-4 block w-full rounded border border-gray-300 px-3 py-2';
  return (
    <form onSubmit={submit} className="max-w-md mx-auto mt-12 p-8 bg-white shadow rounded-lg">
      <h1 className="text-2xl font-bold mb-6">Open a project</h1>
      {failure && <ErrorBanner message={failure} />}
      <label>
        Project ID
        <input required value={projectId} onChange={(e) => setProjectId(e.target.value)} className={field} />
      </label>
      <label>
        API key
        <input
          required
          type="password"
          autoComplete="off"
          value={apiKey}
          onChange={(e) => setApiKey(e.target.value)}
          className={field}
        />
      </label>
      <button
        disabled={checking}
        className="w-full bg-blue-600 text-white py-2 px-4 rounded hover:bg-blue-700 disabled:opacity-50"
      >
        {checking ? 'Checking…' : 'Open'}
      </button>
    </form>
  );
}
