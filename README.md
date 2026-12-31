# FaultReport

Small, self-hosted error tracking. Your apps send errors over HTTP; FaultReport groups repeats, shows them in a dashboard and posts to Slack when one spikes.

**Status: early development.** It is not ready for production or paying customers. See [what's missing](#not-built-yet).

## Run it

You need Docker.

```bash
docker compose up --build -d
docker compose exec backend faultreport create-project "My app"
```

The second command prints a project ID and an API key. The key is shown once, so save it. Open <http://localhost:3000> and enter both.

If you lose a key, replace it:

```bash
docker compose exec backend faultreport rotate-key <project-id>
```

### Settings

Set these in a `.env` file next to `docker-compose.yml`.

| Setting | Purpose |
| --- | --- |
| `POSTGRES_PASSWORD` | Database password. Set it before the first start. |
| `SLACK_WEBHOOK_URL` | Where spike alerts go. No alerts are sent without it. |
| `BACKEND_PORT` | Port for the API on your machine. Defaults to 8000; change it if something else uses that. |
| `ALLOWED_ORIGINS` | Comma-separated hosts, such as `myapp.com`, whose web pages may report errors. Servers don't need this. |

## Report an error

There is no SDK yet, so send a request:

```js
async function reportError(error) {
  await fetch(`http://localhost:8000/api/projects/${PROJECT_ID}/errors`, {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${API_KEY}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      message: error.message,
      stack: error.stack,
      context: { url: 'https://myapp.com/checkout' },
    }),
  });
}
```

`message` (up to 1,024 bytes) and `context.url` (up to 2,048 bytes) are required. `context` can hold any other fields. A stack is cut at 64 KB, and a whole request may be up to 256 KB. **The same key can also read a project's errors, so don't put it in public web pages.**

| Request | Result |
| --- | --- |
| `POST /api/projects/{id}/errors` | Report an error |
| `GET /api/projects/{id}/errors` | The 100 most recently seen errors, without their stack and context |
| `GET /api/projects/{id}/errors/{error_id}` | One error in full |
| `POST /api/projects` | Create a project, using a Firebase ID token. Needs `FIREBASE_PROJECT_ID` |
| `GET /api/health` | Server and database status |

## How it behaves

- **Grouping:** errors with the same message, first 10 stack lines and URL (ignoring `?` and `#`) are one error with a count. Messages that differ at all, such as "User 1 not found" and "User 2 not found", are separate errors.
- **Alerts:** Slack is told when an error is seen more than 10 times in 5 minutes, at most once every 5 minutes per error and 5 times per project.
- **Limit:** 10,000 reports an hour per project. Beyond that the API answers `429`.
- **Outages:** if the database can't be reached the API answers `503`, and it recovers without a restart. Reports refused in that time are not queued, so the sender should retry.
- **History:** every report is also written to an append-only `ledger` table.

## Not built yet

- User accounts and login in the dashboard
- Separate report-only keys that are safe in web pages
- SDKs
- Deleting old errors automatically, and data export
- Email alerts, billing and a hosted version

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
