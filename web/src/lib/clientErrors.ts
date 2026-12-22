/**
 * Best-effort, privacy-safe client error reporting.
 *
 * Payloads contain only a truncated error message/stack, React component
 * stack and the current pathname (never query strings, hashes, cookies,
 * storage, credentials or operator keys). Failures are swallowed so the
 * ErrorBoundary recovery UI is never disrupted.
 */

const MAX_MESSAGE_CHARS = 500
const MAX_STACK_CHARS = 2000
const MAX_PATH_CHARS = 200
const DEFAULT_ENDPOINT = '/api/client-errors'

export interface ClientErrorPayload {
  message: string
  stack?: string
  component_stack?: string
  path?: string
}

function cleanText(value: string): string {
  let out = ''
  for (const ch of value) {
    const code = ch.codePointAt(0) ?? 0
    out += code <= 0x1f || code === 0x7f ? ' ' : ch
  }
  return out
}

function truncate(value: string, max: number): string {
  return value.slice(0, max)
}

function sanitizePath(raw: string | null | undefined): string | undefined {
  if (!raw) {
    return undefined
  }
  const path = raw.split(/[?#]/, 1)[0]?.trim()
  if (!path) {
    return undefined
  }
  const cleaned = truncate(cleanText(path), MAX_PATH_CHARS).trim()
  return cleaned || undefined
}

/** Resolves the reporting endpoint; set `VITE_CLIENT_ERROR_ENDPOINT=off` to disable. */
export function clientErrorEndpoint(): string | null {
  const configured = import.meta.env.VITE_CLIENT_ERROR_ENDPOINT
  if (typeof configured !== 'string' || configured.trim() === '') {
    return DEFAULT_ENDPOINT
  }
  const endpoint = configured.trim()
  return endpoint.toLowerCase() === 'off' ? null : endpoint
}

/** Builds the sanitized JSON body posted to `/api/client-errors`. */
export function buildClientErrorPayload(
  error: unknown,
  componentStack?: string | null,
  path?: string | null,
): ClientErrorPayload {
  let message = 'Unknown client error'
  let stack: string | undefined
  if (error instanceof Error) {
    message = error.message || error.name || message
    stack = error.stack
  } else if (typeof error === 'string' && error.trim() !== '') {
    message = error
  }
  const payload: ClientErrorPayload = {
    message: truncate(cleanText(message).trim(), MAX_MESSAGE_CHARS) || 'Unknown client error',
  }
  if (stack) {
    const cleanStack = truncate(cleanText(stack), MAX_STACK_CHARS).trim()
    if (cleanStack) {
      payload.stack = cleanStack
    }
  }
  if (componentStack) {
    const cleanComponentStack = truncate(cleanText(componentStack), MAX_STACK_CHARS).trim()
    if (cleanComponentStack) {
      payload.component_stack = cleanComponentStack
    }
  }
  const currentPath = path ?? (typeof window !== 'undefined' ? window.location.pathname : null)
  const cleanPath = sanitizePath(currentPath)
  if (cleanPath) {
    payload.path = cleanPath
  }
  return payload
}

/** Posts one sanitized error report; never throws. */
export async function reportClientError(
  error: unknown,
  componentStack?: string | null,
): Promise<void> {
  const endpoint = clientErrorEndpoint()
  if (!endpoint) {
    return
  }
  try {
    const payload = buildClientErrorPayload(error, componentStack)
    await fetch(endpoint, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify(payload),
      credentials: 'omit',
      keepalive: true,
    })
  } catch {
    // Reporting is best-effort and must never mask the recovery UI.
  }
}
