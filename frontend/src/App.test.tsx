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
  first_seen_at: '2026-01-01T00:00:00Z',
  last_seen_at: '2026-01-01T00:00:00Z',
};

function mockServer(status: number, body: unknown = {}) {
  const fetchMock = vi.fn(async (url: string) =>
    Response.json(url.endsWith('/e1') ? error : body, { status }),
  );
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

it('opens a project, lists its errors and shows one', async () => {
  const fetchMock = mockServer(200, { errors: [error] });
  await openProject();

  await userEvent.click(await screen.findByRole('link', { name: 'boom' }));
  expect(await screen.findByText('at app.js:1')).toBeInTheDocument();
  expect(screen.getByText(/Seen 3 times/)).toBeInTheDocument();
  expect(fetchMock).toHaveBeenLastCalledWith('/api/projects/p1/errors/e1', {
    headers: { Authorization: 'Bearer frp_key' },
  });
});

it('says when there are no errors', async () => {
  mockServer(200, { errors: [] });
  await openProject();
  expect(await screen.findByText('No errors reported yet.')).toBeInTheDocument();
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
