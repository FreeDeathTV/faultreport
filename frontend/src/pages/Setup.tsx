import { useEffect, useState } from 'react';
import { getProject, type Connection } from '../api/client';
import { ErrorBanner } from '../components/ErrorBanner';
import type { Project } from '../types';

const APPS = [
  {
    name: 'Website',
    install: 'npm install @sentry/browser',
    code: (dsn: string) =>
      `import * as Sentry from '@sentry/browser';\n\nSentry.init({ dsn: '${dsn}' });`,
  },
  {
    name: 'React',
    install: 'npm install @sentry/react',
    code: (dsn: string) =>
      `import * as Sentry from '@sentry/react';\n\nSentry.init({ dsn: '${dsn}' });`,
  },
  {
    name: 'Node',
    install: 'npm install @sentry/node',
    code: (dsn: string) =>
      `// Run this before importing anything else\nimport * as Sentry from '@sentry/node';\n\nSentry.init({ dsn: '${dsn}' });`,
  },
  {
    name: 'Python',
    install: 'pip install sentry-sdk',
    code: (dsn: string) => `import sentry_sdk\n\nsentry_sdk.init(dsn="${dsn}")`,
  },
];

export function Setup({ connection }: { connection: Connection }) {
  const [project, setProject] = useState<Project | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [app, setApp] = useState(APPS[0]);

  useEffect(() => {
    getProject(connection)
      .then(setProject)
      .catch((err: Error) => setFailure(err.message));
  }, [connection]);

  if (failure) return <ErrorBanner message={failure} />;
  if (!project) return <p>Loading…</p>;

  const code = 'bg-gray-900 text-gray-100 p-4 rounded text-sm font-mono overflow-x-auto mb-6';
  return (
    <section className="bg-white rounded-lg shadow p-6 max-w-3xl">
      <h1 className="text-2xl font-bold mb-2">Connect an app to {project.name}</h1>
      <p className="text-gray-600 mb-6">
        FaultReport works with Sentry’s open-source SDKs, so uncaught errors are reported for you.
      </p>
      <div className="flex gap-2 mb-6">
        {APPS.map((option) => (
          <button
            key={option.name}
            aria-pressed={option === app}
            onClick={() => setApp(option)}
            className={`px-4 py-1.5 rounded border ${option === app ? 'bg-blue-600 border-blue-600 text-white' : 'border-gray-300 hover:bg-gray-50'}`}
          >
            {option.name}
          </button>
        ))}
      </div>
      <h2 className="font-medium mb-2">1. Install</h2>
      <pre className={code}>{app.install}</pre>
      <h2 className="font-medium mb-2">2. Add this where your app starts</h2>
      <pre className={code}>{app.code(project.dsn)}</pre>
      <p className="text-gray-600">
        The address in this code can only report errors, not read them, so it is safe in a public
        website. Your API key is not: keep that private.
      </p>
    </section>
  );
}
