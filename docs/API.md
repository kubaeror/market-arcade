# VAULT730 API

Conventions shared by every endpoint; Task 4 and later tasks extend this file
with their own sections.

## Conventions

- Base path: everything lives under `/api` (served same-origin through Caddy
  and the Vite dev proxy).
- Requests and responses are JSON (`Content-Type: application/json`).
- **Errors** always use the envelope:

  ```json
  { "error": { "code": "snake_case", "message": "human readable" } }
  ```

  Unknown routes under `/api/*` return `404` with `code: "not_found"`.
- Amounts are integer USD cents. Percentages are basis points. The frontend
  formats only (see `web/src/lib/format.ts`).

## Health

### `GET /api/health`

Liveness plus database reachability. No auth.

**200 OK**

```json
{ "status": "ok", "version": "0.1.0", "database": "ok" }
```

`database` is `"ok"` when the last bounded `SELECT 1` probe succeeded and
`"unavailable"` when no database is configured or the probe failed. `status`
is `"ok"` while the process serves requests.
