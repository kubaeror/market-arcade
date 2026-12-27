/**
 * Shared cursor/page/filter contract helpers aligned with the server pagination
 * envelopes (T29/T49). Client params are always bounded before they are sent:
 * search text is trimmed and capped, limits are defaulted/clamped, and
 * oversized cursors are dropped rather than forwarded.
 */

import { AGENT_ARCHETYPE_OPTIONS, AGENT_STATUS_OPTIONS } from './agents'

export const MAX_QUERY_LENGTH = 100
export const MAX_CURSOR_LENGTH = 200
export const AGENT_MAX_CURSOR_LENGTH = 160
export const AGENT_ARCHETYPE_MAX_LENGTH = 64
export const AGENT_DIRECTORY_DEFAULT_LIMIT = 20
export const AGENT_DIRECTORY_MAX_LIMIT = 100
export const LEADERBOARD_PAGE_LIMIT = 25
export const LEADERBOARD_MAX_LIMIT = 200
export const LIST_MAX_LIMIT = 200
export const LIST_DEFAULT_LIMIT = 50
export const TAPE_ROLLUP_BUCKET_MS = 300_000
export const PORTFOLIO_HISTORY_DEFAULT_LIMIT = 90
export const NOTIFICATIONS_DEFAULT_LIMIT = 20
export const NOTIFICATIONS_MAX_LIMIT = 100

export interface CursorEnvelope<T> {
  items: T[]
  total: number
  limit?: number
  next_cursor?: string | number | null
}

export interface NormalizedListQuery {
  limit: number
  cursor?: string
}

export interface NormalizedTapeQuery {
  limit: number
  cursor?: string
  rollup_ms?: number
}

export interface NormalizedPortfolioHistoryQuery {
  limit: number
  cursor?: string
}

export interface NormalizedNotificationsQuery {
  limit: number
  query?: string
  cursor?: string
  unread?: boolean
  kind?: string
}

export interface AgentDirectoryQueryParams {
  query?: string
  archetype?: string
  status?: string
  limit?: number
  cursor?: string
}

export interface NormalizedAgentDirectoryQuery {
  query?: string
  archetype?: string
  status?: string
  limit: number
  cursor?: string
}

export type LeaderboardParticipantType = 'all' | 'profiles' | 'bots'

export interface LeaderboardQueryParams {
  type?: LeaderboardParticipantType
  division?: string
  query?: string
  archetype?: string
  status?: string
  limit?: number
  cursor?: string
}

export interface NormalizedLeaderboardQuery {
  type: LeaderboardParticipantType
  division?: string
  query?: string
  archetype?: string
  status?: string
  limit: number
  cursor?: string
}

function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).length
}

function truncateUtf8Bytes(value: string, maxBytes: number): string {
  const cap = Math.max(1, Math.floor(maxBytes))
  if (utf8ByteLength(value) <= cap) {
    return value
  }
  let truncated = ''
  let used = 0
  for (const char of value) {
    const size = utf8ByteLength(char)
    if (used + size > cap) {
      break
    }
    truncated += char
    used += size
  }
  return truncated
}

/** Trims search text and caps it at the server's UTF-8 byte length limit. */
export function normalizeSearchQuery(
  raw: string | null | undefined,
  maxLength = MAX_QUERY_LENGTH,
): string | undefined {
  const trimmed = raw?.trim()
  if (!trimmed) {
    return undefined
  }
  const truncated = truncateUtf8Bytes(trimmed, maxLength)
  return truncated || undefined
}

/** Trims a cursor and rejects empty values or ones over the byte limit. */
export function normalizeCursor(
  raw: string | null | undefined,
  maxLength = MAX_CURSOR_LENGTH,
): string | undefined {
  const trimmed = raw?.trim()
  if (!trimmed || utf8ByteLength(trimmed) > maxLength) {
    return undefined
  }
  return trimmed
}

function clampLimit(limit: number | undefined, fallback: number, max: number): number {
  if (limit == null || !Number.isFinite(limit) || limit <= 0) {
    return fallback
  }
  return Math.min(max, Math.max(1, Math.trunc(limit)))
}

const VALID_ARCHETYPES = new Set<string>(AGENT_ARCHETYPE_OPTIONS.map((option) => option.value))
const VALID_STATUSES = new Set<string>(
  AGENT_STATUS_OPTIONS.filter((option) => option.value !== 'all').map((option) => option.value),
)

function normalizeArchetype(raw: string | null | undefined): string | undefined {
  const value = raw?.trim().toLowerCase()
  return value && VALID_ARCHETYPES.has(value) ? value : undefined
}

function normalizeStatus(raw: string | null | undefined): string | undefined {
  const value = raw?.trim().toLowerCase()
  return value && VALID_STATUSES.has(value) ? value : undefined
}

export function normalizeAgentDirectoryQuery(
  params: AgentDirectoryQueryParams = {},
): NormalizedAgentDirectoryQuery {
  const normalized: NormalizedAgentDirectoryQuery = {
    limit: clampLimit(
      params.limit,
      AGENT_DIRECTORY_DEFAULT_LIMIT,
      AGENT_DIRECTORY_MAX_LIMIT,
    ),
  }
  const query = normalizeSearchQuery(params.query)
  const archetype = normalizeArchetype(params.archetype)
  const status = normalizeStatus(params.status)
  const cursor = normalizeCursor(params.cursor, AGENT_MAX_CURSOR_LENGTH)
  if (query) normalized.query = query
  if (archetype) normalized.archetype = archetype
  if (status) normalized.status = status
  if (cursor) normalized.cursor = cursor
  return normalized
}

export function normalizeLeaderboardQuery(
  params: LeaderboardQueryParams = {},
): NormalizedLeaderboardQuery {
  const type: LeaderboardParticipantType = ['all', 'profiles', 'bots'].includes(
    params.type ?? '',
  )
    ? (params.type as LeaderboardParticipantType)
    : 'all'
  const normalized: NormalizedLeaderboardQuery = {
    type,
    limit: clampLimit(params.limit, LEADERBOARD_PAGE_LIMIT, LEADERBOARD_MAX_LIMIT),
  }
  const division = normalizeSearchQuery(params.division, 100)
  const query = normalizeSearchQuery(params.query)
  const archetype = normalizeArchetype(params.archetype)
  const status = normalizeStatus(params.status)
  const cursor = normalizeCursor(params.cursor, MAX_CURSOR_LENGTH)
  if (division) normalized.division = division
  if (query) normalized.query = query
  if (archetype) normalized.archetype = archetype
  if (status) normalized.status = status
  if (cursor) normalized.cursor = cursor
  return normalized
}

/** Clamps a list limit into `1..max`, falling back on invalid/zero values. */
export function normalizeListLimit(
  limit: number | undefined,
  fallback = LIST_DEFAULT_LIMIT,
  max = LIST_MAX_LIMIT,
): number {
  return clampLimit(limit, Math.min(fallback, max), max)
}

/** Normalizes a bounded offset/id list query (`limit`, `cursor`). */
export function normalizeListQuery(
  params: { limit?: number; cursor?: string | number | null } = {},
  fallbackLimit = LIST_DEFAULT_LIMIT,
  maxLimit = LIST_MAX_LIMIT,
): NormalizedListQuery {
  const normalized: NormalizedListQuery = {
    limit: normalizeListLimit(params.limit, fallbackLimit, maxLimit),
  }
  const cursor = normalizeCursor(
    typeof params.cursor === 'number' ? String(params.cursor) : params.cursor,
    AGENT_MAX_CURSOR_LENGTH,
  )
  if (cursor) {
    normalized.cursor = cursor
  }
  return normalized
}

/** Normalizes public tape query params before hitting `/api/tape`. */
export function normalizeTapeQuery(
  params: {
    limit?: number
    cursor?: string | number | null
    rollup_ms?: number | null
  } = {},
): NormalizedTapeQuery {
  const normalized: NormalizedTapeQuery = {
    limit: normalizeListLimit(params.limit, LIST_DEFAULT_LIMIT, LIST_MAX_LIMIT),
  }
  const cursor = normalizeCursor(
    typeof params.cursor === 'number' ? String(params.cursor) : params.cursor,
    AGENT_MAX_CURSOR_LENGTH,
  )
  if (cursor) {
    normalized.cursor = cursor
  }
  const rollup = params.rollup_ms
  if (
    typeof rollup === 'number' &&
    Number.isFinite(rollup) &&
    rollup >= TAPE_ROLLUP_BUCKET_MS &&
    rollup <= TAPE_ROLLUP_BUCKET_MS * 24 * 7 &&
    rollup % TAPE_ROLLUP_BUCKET_MS === 0
  ) {
    normalized.rollup_ms = Math.trunc(rollup)
  }
  return normalized
}

/** Normalizes `/api/portfolio/history` cursor pagination (cap 90). */
export function normalizePortfolioHistoryQuery(params: {
  limit?: number
  cursor?: string | null
} = {}): NormalizedPortfolioHistoryQuery {
  const normalized: NormalizedPortfolioHistoryQuery = {
    limit: normalizeListLimit(
      params.limit,
      PORTFOLIO_HISTORY_DEFAULT_LIMIT,
      PORTFOLIO_HISTORY_DEFAULT_LIMIT,
    ),
  }
  const cursor = normalizeCursor(params.cursor, AGENT_MAX_CURSOR_LENGTH)
  if (cursor) {
    normalized.cursor = cursor
  }
  return normalized
}

/** Normalizes `/api/me/notifications` filters/cursor pagination. */
export function normalizeNotificationsQuery(
  params: {
    limit?: number
    query?: string
    cursor?: string | null
    unread?: boolean
    kind?: string
  } = {},
): NormalizedNotificationsQuery {
  const normalized: NormalizedNotificationsQuery = {
    limit: normalizeListLimit(
      params.limit,
      NOTIFICATIONS_DEFAULT_LIMIT,
      NOTIFICATIONS_MAX_LIMIT,
    ),
  }
  const query = normalizeSearchQuery(params.query)
  const cursor = normalizeCursor(params.cursor, AGENT_MAX_CURSOR_LENGTH)
  const kind = params.kind?.trim()
  if (query) normalized.query = query
  if (cursor) normalized.cursor = cursor
  if (params.unread) normalized.unread = true
  if (kind && kind.length <= 64) normalized.kind = kind
  return normalized
}

/** Returns a bounded page count for cursor/page status copy. */
export function computeTotalPages(total: number, limit: number): number {
  if (!Number.isFinite(total) || total <= 0 || !Number.isFinite(limit) || limit <= 0) {
    return 1
  }
  return Math.max(1, Math.ceil(total / Math.trunc(limit)))
}
