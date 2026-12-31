import type { ErrorRecord, ErrorSummary, Project, Status } from '../types';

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

async function call<T>(connection: Connection, path: string, body?: unknown): Promise<T> {
  const project = encodeURIComponent(connection.projectId);
  const headers: Record<string, string> = { Authorization: `Bearer ${connection.apiKey}` };
  if (body) headers['Content-Type'] = 'application/json';

  let res: Response;
  try {
    res = await fetch(`/api/projects/${project}${path}`, {
      method: body ? 'POST' : 'GET',
      headers,
      body: body ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new Error('Could not reach the FaultReport server.');
  }
  if (res.status === 401) throw new Error('That API key does not match this project.');
  if (res.status === 403) throw new Error('That is a report-only key. Use the API key, which starts with frp_.');
  if (res.status === 404) throw new Error('Not found. Check the project ID.');
  if (!res.ok) throw new Error(`The server returned an error (${res.status}).`);
  return (await res.json()) as T;
}

export function getProject(connection: Connection): Promise<Project> {
  return call(connection, '');
}

export async function listErrors(connection: Connection, status: Status): Promise<ErrorSummary[]> {
  return (await call<{ errors: ErrorSummary[] }>(connection, `/errors?status=${status}`)).errors;
}

export function getError(connection: Connection, errorId: string): Promise<ErrorRecord> {
  return call(connection, `/errors/${encodeURIComponent(errorId)}`);
}

export async function setStatus(connection: Connection, errorId: string, status: Status) {
  await call(connection, `/errors/${encodeURIComponent(errorId)}/status`, { status });
}
