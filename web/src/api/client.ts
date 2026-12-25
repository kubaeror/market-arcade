/**
 * Typed same-origin fetch wrapper for `/api/*`.
 * Normalizes the structured `{error:{code,message,...extras}}` envelope into
 * an `ApiError` with status, code, message and extra fields (e.g.
 * `active_profile` on 409 `session_active`). No component calls `fetch`
 * directly.
 */

import { lockErrorMessage } from '../lib/locks'
import { NON_TRADABLE_ERROR_MESSAGE } from '../lib/tradability'

export class ApiError extends Error {
  readonly status: number
  readonly code: string
  readonly details: Record<string, unknown>

  constructor(status: number, code: string, message: string, details: Record<string, unknown> = {}) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
    this.details = details
  }

  hasCode(...codes: string[]): boolean {
    return codes.includes(this.code)
  }

  /** Returns a documented extra field from the error envelope, if present. */
  extra<T>(key: string): T | undefined {
    return this.details[key] as T | undefined
  }
}

export function isApiError(error: unknown): error is ApiError {
  return error instanceof ApiError
}

/** User-facing message with a graceful fallback for non-API failures. */
export function errorMessage(error: unknown): string {
  const lockMessage = lockErrorMessage(error)
  if (lockMessage) {
    return lockMessage
  }
  if (error instanceof ApiError) {
    if (error.code === 'item_not_tradable') {
      return NON_TRADABLE_ERROR_MESSAGE
    }
    return error.message
  }
  if (error instanceof Error && error.message) {
    return error.message
  }
  return 'Something went wrong. Please try again.'
}

/**
 * Friendly message for any thrown error (API envelope, plain engine error or
 * unknown failure) without prefixing raw error codes into primary copy.
 */
export function formatApiError(error: unknown): string {
  const lockMessage = lockErrorMessage(error)
  if (lockMessage) {
    return lockMessage
  }
  if (error instanceof ApiError) {
    if (error.code === 'item_not_tradable') {
      return NON_TRADABLE_ERROR_MESSAGE
    }
    return error.message?.trim() || 'Something went wrong. Please try again.'
  }
  if (error && typeof error === 'object' && 'message' in error) {
    const message = (error as { message?: unknown }).message
    if (typeof message === 'string' && message.trim()) {
      return message.trim()
    }
  }
  if (error instanceof Error && error.message.trim()) {
    return error.message.trim()
  }
  return 'Something went wrong. Please try again.'
}

/** Raw error code for secondary tooltips/disclosures (never primary copy). */
export function apiErrorCode(error: unknown): string | null {
  if (error instanceof ApiError && error.code) {
    return error.code
  }
  if (error && typeof error === 'object' && 'code' in error) {
    const code = (error as { code?: unknown }).code
    if (typeof code === 'string' && code.trim()) {
      return code.trim()
    }
  }
  return null
}

export type QueryParams = Record<
  string,
  string | number | boolean | null | undefined | Array<string | number>
>

export function buildQuery(params?: QueryParams): string {
  if (!params) {
    return ''
  }
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null || value === '') {
      continue
    }
    if (Array.isArray(value)) {
      for (const entry of value) {
        if (entry !== undefined && entry !== null && entry !== '') {
          search.append(key, String(entry))
        }
      }
    } else {
      search.set(key, String(value))
    }
  }
  const encoded = search.toString()
  return encoded ? `?${encoded}` : ''
}

export interface RequestOptions {
  method?: string
  body?: unknown
  signal?: AbortSignal
  query?: QueryParams
  headers?: Record<string, string>
  /** Fetch cache mode (e.g. `no-cache` for ETag-revalidated catalog reads). */
  cache?: RequestCache
}

const API_BASE = '/api'

async function parseEnvelope(response: Response): Promise<unknown> {
  const text = await response.text()
  if (!text) {
    return null
  }
  try {
    return JSON.parse(text)
  } catch {
    return { raw: text }
  }
}

export async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const { method = 'GET', body, signal, query, headers: extraHeaders, cache } = options
  const url = `${API_BASE}${path}${buildQuery(query)}`
  const headers: Record<string, string> = { Accept: 'application/json', ...extraHeaders }
  const init: RequestInit = {
    method,
    credentials: 'same-origin',
    headers,
    signal,
    ...(cache ? { cache } : {}),
  }
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json'
    init.body = JSON.stringify(body)
  }

  let response: Response
  try {
    response = await fetch(url, init)
  } catch (error) {
    if (error instanceof DOMException && error.name === 'AbortError') {
      throw error
    }
    throw new ApiError(
      0,
      'network_error',
      'Cannot reach the VAULT730 server. Check your connection and try again.',
    )
  }

  const payload = await parseEnvelope(response)
  if (!response.ok) {
    const envelope =
      payload && typeof payload === 'object' && 'error' in payload
        ? (payload as { error: Record<string, unknown> }).error
        : null
    if (envelope && typeof envelope === 'object') {
      const code = typeof envelope.code === 'string' ? envelope.code : 'unknown_error'
      const message =
        typeof envelope.message === 'string' ? envelope.message : 'Request failed'
      const { code: _code, message: _message, ...details } = envelope
      void _code
      void _message
      throw new ApiError(response.status, code, message, details)
    }
    throw new ApiError(
      response.status,
      'http_error',
      `Request failed with status ${response.status}`,
    )
  }
  return payload as T
}

export const api = {
  get<T>(path: string, query?: QueryParams, signal?: AbortSignal): Promise<T> {
    return request<T>(path, { method: 'GET', query, signal })
  },
  post<T>(path: string, body: unknown = {}, signal?: AbortSignal): Promise<T> {
    return request<T>(path, { method: 'POST', body, signal })
  },
  put<T>(path: string, body: unknown = {}, signal?: AbortSignal): Promise<T> {
    return request<T>(path, { method: 'PUT', body, signal })
  },
  patch<T>(path: string, body: unknown = {}, signal?: AbortSignal): Promise<T> {
    return request<T>(path, { method: 'PATCH', body, signal })
  },
  del<T>(path: string, signal?: AbortSignal): Promise<T> {
    return request<T>(path, { method: 'DELETE', signal })
  },
}
