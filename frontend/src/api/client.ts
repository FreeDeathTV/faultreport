import type { ErrorRecord, ErrorSummary } from '../types';

export interface Connection {
  projectId: string;
  apiKey: string;
}

const STORAGE_KEY = 'faultreport.connection';

// Kept for this browser tab only.
export function loadConnection(): Connection | null {
  const saved = sessionStorage.getItem(STORAGE_KEY);
  return saved ? (JSON.parse(saved) as Connection) : null;
}

export function saveConnection(connection: Connection) {
  sessionStorage.setItem(STORAGE_KEY, JSON.stringify(connection));
}

export function clearConnection() {
  sessionStorage.removeItem(STORAGE_KEY);
}

async function get<T>(connection: Connection, path: string): Promise<T> {
  const project = encodeURIComponent(connection.projectId);
  let res: Response;
  try {
    res = await fetch(`/api/projects/${project}${path}`, {
      headers: { Authorization: `Bearer ${connection.apiKey}` },
    });
  } catch {
    throw new Error('Could not reach the FaultReport server.');
  }
  if (res.status === 401) throw new Error('That API key does not match this project.');
  if (res.status === 404) throw new Error('Not found. Check the project ID.');
  if (!res.ok) throw new Error(`The server returned an error (${res.status}).`);
  return (await res.json()) as T;
}

export async function listErrors(connection: Connection): Promise<ErrorSummary[]> {
  return (await get<{ errors: ErrorSummary[] }>(connection, '/errors')).errors;
}

export function getError(connection: Connection, errorId: string): Promise<ErrorRecord> {
  return get(connection, `/errors/${encodeURIComponent(errorId)}`);
}
