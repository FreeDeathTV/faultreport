import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import App from './App';

const error = {
  id: 'e1',
  hash: 'h',
  message: 'boom',
  stack: 'at app.js:1',
  context: { url: 'https://example.com' },
  count: 3,
  status: 'active',
  first_seen_at: '2026-01-01T00:00:00Z',
  last_seen_at: '2026-01-01T00:00:00Z',
};

function mockServer(status: number, errors: unknown[] = []) {
  const fetchMock = vi.fn(async (url: string) => {
    if (url.includes('/errors/')) return Response.json(error, { status });
    if (url.includes('/errors')) return Response.json({ errors }, { status });
    return Response.json({ name: 'Shop', dsn: 'https://key@host/1' }, { status });
  });
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
}

async function openProject() {
  render(<App />);
  await userEvent.type(screen.getByLabelText('Project ID'), 'p1');
  await userEvent.type(screen.getByLabelText('API key'), 'frp_key');
  await userEvent.click(screen.getByRole('button', { name: 'Open' }));
}

afterEach(() => {
  cleanup();
  sessionStorage.clear();
  window.history.replaceState(null, '', '/');
  vi.unstubAllGlobals();
});

it('opens a project, lists its errors and resolves one', async () => {
  const fetchMock = mockServer(200, [error]);
  await openProject();

  await userEvent.click(await screen.findByRole('link', { name: 'boom' }));
  expect(await screen.findByText('at app.js:1')).toBeInTheDocument();
  expect(screen.getByText(/Seen 3 times/)).toBeInTheDocument();

  await userEvent.click(screen.getByRole('button', { name: 'Resolve' }));
  expect(await screen.findByRole('button', { name: 'Reopen' })).toBeInTheDocument();
  expect(fetchMock).toHaveBeenLastCalledWith(
    '/api/projects/p1/errors/e1/status',
    expect.objectContaining({ method: 'POST', body: '{"status":"resolved"}' }),
  );
});

it('leads a new project to its setup code', async () => {
  mockServer(200);
  await openProject();
  await userEvent.click(await screen.findByRole('link', { name: 'set one up' }));
  await userEvent.click(await screen.findByRole('button', { name: 'Python' }));
  expect(screen.getByText(/sentry_sdk.init\(dsn="https:\/\/key@host\/1"\)/)).toBeInTheDocument();
});

it('shows a wrong key as a failure', async () => {
  mockServer(401);
  await openProject();
  expect(await screen.findByRole('alert')).toHaveTextContent('API key does not match');
});

it('shows an unreachable server as a failure', async () => {
  vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
  await openProject();
  expect(await screen.findByRole('alert')).toHaveTextContent('Could not reach');
});
