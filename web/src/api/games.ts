/**
 * VAULT730 Games Arcade API contracts and typed calls.
 *
 * Mirrors the Rust DTOs in `docs/API.md` (Phase-B games endpoints). The
 * browser never computes odds, EV/RTP or outcomes — only formats server
 * values. Public cached payloads never carry per-profile favorite flags;
 * preferences are merged client-side.
 */

import { request, type QueryParams } from './client'
import type {
  BattleQuoteResponse,
  BattleRequest,
  BattleResultResponse,
  ClaimGameProgressionRequest,
  ClaimGameProgressionResponse,
  GameCaseDetailResponse,
  GameCaseQueryParams,
  GameCasesOverviewResponse,
  GameFeedResponse,
  GameHistoryResponse,
  GameLeaderboardQueryParams,
  GameLeaderboardResponse,
  GamePreferencesPatch,
  GamePreferencesResponse,
  GameProgressionResponse,
  GameResultSellPreviewResponse,
  GameResultSellRequest,
  GameResultSellResultResponse,
  GameStatsResponse,
  OpenCaseResponse,
  OpenGameCasesRequest,
  UpgraderTargetRequest,
  UpgraderTargetResponse,
  UpgradePreviewResponse,
  UpgradeRequest,
  UpgradeResultResponse,
} from './types/games'

export * from './types/games'

function gameQuery(params: GameCaseQueryParams): QueryParams {
  const query: QueryParams = {}
  if (params.family !== undefined) query.family = params.family
  if (params.season !== undefined) query.season = params.season
  if (params.available !== undefined) query.available = params.available
  if (params.rarity !== undefined) query.rarity = params.rarity
  if (params.pool_type !== undefined) query.pool_type = params.pool_type
  if (params.event_tag !== undefined) query.event_tag = params.event_tag
  if (params.sort !== undefined) query.sort = params.sort
  if (params.order !== undefined) query.order = params.order
  return query
}

const IDEMPOTENCY_HEADER = 'X-Idempotency-Key'

export const gamesApi = {
  overview: (params: GameCaseQueryParams = {}) =>
    request<GameCasesOverviewResponse>('/games/overview', {
      method: 'GET',
      query: gameQuery(params),
    }),
  caseDetail: (caseId: string) =>
    request<GameCaseDetailResponse>(`/games/cases/${encodeURIComponent(caseId)}`),
  openCase: (caseId: string, body: OpenGameCasesRequest, idempotencyKey: string) =>
    request<OpenCaseResponse>(`/games/cases/${encodeURIComponent(caseId)}/open`, {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  history: (params: { cursor?: string; limit?: number } = {}) =>
    request<GameHistoryResponse>('/games/history', {
      method: 'GET',
      query: { cursor: params.cursor, limit: params.limit },
    }),
  stats: () => request<GameStatsResponse>('/games/stats'),
  preferences: () => request<GamePreferencesResponse>('/games/preferences'),
  updatePreferences: (body: GamePreferencesPatch, idempotencyKey: string) =>
    request<GamePreferencesResponse>('/games/preferences', {
      method: 'PATCH',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  feed: (limit?: number) =>
    request<GameFeedResponse>('/games/feed', {
      method: 'GET',
      query: limit === undefined ? {} : { limit },
    }),
  sellResultsPreview: (body: GameResultSellRequest) =>
    request<GameResultSellPreviewResponse>('/games/result-actions/sell-to-vault/preview', {
      method: 'POST',
      body,
    }),
  sellResults: (body: GameResultSellRequest, idempotencyKey: string) =>
    request<GameResultSellResultResponse>('/games/result-actions/sell-to-vault', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  upgraderTargets: (body: UpgraderTargetRequest) =>
    request<UpgraderTargetResponse>('/games/upgrader/targets', {
      method: 'POST',
      body,
    }),
  upgraderPreview: (body: UpgradeRequest) =>
    request<UpgradePreviewResponse>('/games/upgrader/preview', {
      method: 'POST',
      body,
    }),
  executeUpgrade: (body: UpgradeRequest, idempotencyKey: string) =>
    request<UpgradeResultResponse>('/games/upgrader/execute', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  battleQuote: (body: BattleRequest) =>
    request<BattleQuoteResponse>('/games/battles/quote', {
      method: 'POST',
      body,
    }),
  executeBattle: (body: BattleRequest, idempotencyKey: string) =>
    request<BattleResultResponse>('/games/battles', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  progression: () => request<GameProgressionResponse>('/games/progression'),
  claimProgression: (
    body: ClaimGameProgressionRequest,
    idempotencyKey: string,
  ) =>
    request<ClaimGameProgressionResponse>('/games/progression/claim', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  leaderboards: (params: GameLeaderboardQueryParams) =>
    request<GameLeaderboardResponse>('/games/leaderboards', {
      method: 'GET',
      query: {
        scope: params.scope,
        board: params.board,
        limit: params.limit,
      },
    }),
}
