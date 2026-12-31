# FaultReport

Small, self-hosted error tracking that works with Sentry's open-source SDKs. FaultReport groups repeated errors, shows them in a dashboard and posts to Slack when one spikes.

FaultReport is an independent project, not connected to or endorsed by Sentry.

**Status: early development.** It is not ready for production or paying customers. See [what's missing](#not-built-yet).

## Run it

You need Docker.

```bash
docker compose up --build -d
docker compose exec backend faultreport create-project "My app"
```

The second command prints three things:

- a **project ID** and an **API key**, which open the dashboard at <http://localhost:3000>. The key is shown once, so save it, and keep it private.
- a **DSN**, which goes in your app. It can only report errors, so it is safe in a public website.

If you lose the API key, or someone abuses your DSN, replace it:

```bash
docker compose exec backend faultreport rotate-key <project-id>
docker compose exec backend faultreport rotate-dsn <project-id>
```

### Settings

Set these in a `.env` file next to `docker-compose.yml`.

| Setting | Purpose |
| --- | --- |
| `POSTGRES_PASSWORD` | Database password. Set it before the first start. |
| `SLACK_WEBHOOK_URL` | Where spike alerts go. No alerts are sent without it. |
| `BACKEND_PORT` | Port for the API on your machine. Defaults to 8000; change it if something else uses that. |
| `PUBLIC_URL` | Where your apps reach the API, such as `https://errors.example.com`. Used in the DSN. |
| `RETENTION_DAYS` | Errors not seen for this many days are deleted. Defaults to 90; 0 keeps everything. |

## Connect an app

Install the Sentry SDK for your language and give it your DSN. For example, in a website:

```js
import * as Sentry from '@sentry/browser';

Sentry.init({ dsn: 'http://<report-key>@localhost:8000/1' });
```

The dashboard's Setup page has this ready to copy for browsers, React, Node and Python. Only errors and messages are used; performance data, session replays and logs are ignored.

### Without an SDK

```js
await fetch(`http://localhost:8000/api/projects/${PROJECT_ID}/errors`, {
  method: 'POST',
  headers: { Authorization: `Bearer ${REPORT_KEY}`, 'Content-Type': 'application/json' },
  body: JSON.stringify({
    message: error.message,
    stack: error.stack,
    context: { url: 'https://myapp.com/checkout' },
  }),
});
```

The report key is the part of the DSN before the `@`. `message` (up to 1,024 bytes) and `context.url` (up to 2,048 bytes) are required. `context` can hold any other fields. A stack is cut at 64 KB, and a whole request may be up to 256 KB.

### API

Everything except reporting needs the API key.

| Request | Result |
| --- | --- |
| `POST /api/projects/{id}/errors` | Report an error |
| `GET /api/projects/{id}/errors?status=active` | The 100 most recently seen `active` or `resolved` errors, without their stack and context |
| `GET /api/projects/{id}/errors/{error_id}` | One error in full |
| `POST /api/projects/{id}/errors/{error_id}/status` | Set to `{"status": "resolved"}` or `"active"` |
| `GET /api/projects/{id}` | Project name and DSN |
| `POST /api/{number}/envelope/` | Used by Sentry's SDKs |
| `POST /api/projects` | Create a project, using a Firebase ID token. Needs `FIREBASE_PROJECT_ID` |
| `GET /api/health` | Server and database status |

## How it behaves

- **Grouping:** SDK errors are grouped by type and by where in your code they happened, so "User 1 not found" and "User 2 not found" are one error. Errors sent without an SDK are grouped by message, first 10 stack lines and URL (ignoring `?` and `#`).
- **Resolving:** a resolved error becomes active again if it recurs.
- **Alerts:** Slack is told when an error is seen more than 10 times in 5 minutes, at most once every 5 minutes per error and 5 times per project.
- **Limit:** 10,000 reports an hour per project. Beyond that the API answers `429`.
- **Outages:** if the database can't be reached the API answers `503`, and it recovers without a restart. Reports refused in that time are not queued, so the sender should retry.
- **Privacy:** request headers and cookies sent by SDKs are dropped, apart from the browser name. User details, tags and extra data are stored if your app sends them.

## Not built yet

- User accounts and login in the dashboard
- Email alerts, and alerts for brand-new errors
- Search, data export and source maps
- A limit on how many different errors a project can store
- Billing and a hosted version

## Develop

You need Rust, Node 22 and Docker.

```bash
docker compose up -d postgres
cp backend/.env.example backend/.env

cd backend && cargo run          # API on :8000
cd frontend && npm ci && npm run dev   # dashboard on :3000
```

Tests, also run by GitHub on every pull request:

```bash
cd backend && cargo test         # creates temporary databases
cd frontend && npm test
```

To load test a running server, from `backend`:

```bash
cargo run --release --example load -- http://localhost:8000 5000 50 100 <project-id>:<api-key>
```

That sends 5,000 reports, 50 at a time, as 100 different errors. They count towards the hourly limit.

## License

MIT
