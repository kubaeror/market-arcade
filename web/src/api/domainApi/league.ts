/** League and leaderboard endpoints. */

import { api, type QueryParams } from '../client'
import {
  normalizeLeaderboardQuery,
  type LeaderboardQueryParams,
  type NormalizedLeaderboardQuery,
} from '../../lib/cursorPagination'
import type {
  LeaderboardResponse,
  LeagueJoinResponse,
  LeagueLeaveResponse,
  LeagueView,
} from '../types'

export const leagueApi = {
  view: () => api.get<LeagueView>('/league'),
  join: () => api.post<LeagueJoinResponse>('/league/join', {}),
  leave: () => api.post<LeagueLeaveResponse>('/league/leave', {}),
  leaderboard: (params: LeaderboardQueryParams = {}) => {
    const safe: NormalizedLeaderboardQuery = normalizeLeaderboardQuery(params)
    return api.get<LeaderboardResponse>('/leaderboard', safe as unknown as QueryParams)
  },
}
