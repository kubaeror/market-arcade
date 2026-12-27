/**
 * Shared cursor/page/filter contract helpers aligned with the server pagination
 * envelopes (T29/T49). Client params are always bounded before they are sent:
 * search text is trimmed and capped, limits are defaulted/clamped, and
 * oversized cursors are dropped rather than forwarded.
 */

export const MAX_QUERY_LENGTH = 100
export const MAX_CURSOR_LENGTH = 200
export const AGENT_MAX_CURSOR_LENGTH = 160
export const AGENT_ARCHETYPE_MAX_LENGTH = 64
export const AGENT_DIRECTORY_DEFAULT_LIMIT = 20
export const AGENT_DIRECTORY_MAX_LIMIT = 100
export const LEADERBOARD_PAGE_LIMIT = 25
export const LEADERBOARD_MAX_LIMIT = 200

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

/** Trims search text and caps it at the server's maximum query length. */
export function normalizeSearchQuery(
  raw: string | null | undefined,
  maxLength = MAX_QUERY_LENGTH,
): string | undefined {
  const trimmed = raw?.trim()
  if (!trimmed) {
    return undefined
  }
  return trimmed.slice(0, Math.max(1, Math.floor(maxLength)))
}

/** Trims a cursor and rejects empty or oversized values. */
export function normalizeCursor(
  raw: string | null | undefined,
  maxLength = MAX_CURSOR_LENGTH,
): string | undefined {
  const trimmed = raw?.trim()
  if (!trimmed || trimmed.length > maxLength) {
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

function normalizeFilter(raw: string | null | undefined, maxLength = 64): string | undefined {
  const trimmed = raw?.trim()
  if (!trimmed || trimmed.toLowerCase() === 'all') {
    return undefined
  }
  return trimmed.slice(0, maxLength)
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
  const archetype = normalizeFilter(params.archetype, AGENT_ARCHETYPE_MAX_LENGTH)
  const status = normalizeFilter(params.status, 32)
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
  const archetype = normalizeFilter(params.archetype, AGENT_ARCHETYPE_MAX_LENGTH)
  const status = normalizeFilter(params.status, 32)
  const cursor = normalizeCursor(params.cursor, MAX_CURSOR_LENGTH)
  if (division) normalized.division = division
  if (query) normalized.query = query
  if (archetype) normalized.archetype = archetype
  if (status) normalized.status = status
  if (cursor) normalized.cursor = cursor
  return normalized
}

/** Returns a bounded page count for cursor/page status copy. */
export function computeTotalPages(total: number, limit: number): number {
  if (!Number.isFinite(total) || total <= 0 || !Number.isFinite(limit) || limit <= 0) {
    return 1
  }
  return Math.max(1, Math.ceil(total / Math.trunc(limit)))
}
