/** Quests, paths, journal, armory and auto-buy rule endpoints. */

import { api } from '../client'
import type {
  ArmoryChallengesResponse,
  ArmoryHistoryView,
  ArmoryOffersResponse,
  ArmoryRedeemResult,
  ArmoryStatusView,
  AutoBuyRuleRequest,
  AutoBuyRuleUpdate,
  AutoBuyRulesResponse,
  BuyPassResult,
  JournalView,
  PathView,
  PathsResponse,
  QuestChooseOutcome,
  QuestClaimOutcome,
  QuestsResponse,
  QuestView,
  TrackQuestResult,
} from '../types'

export const questsApi = {
  list: (
    params: {
      group?: string
      status?: string
      giver?: string
      path?: string
      chapter?: number
      tracked?: boolean
    } = {},
  ) => api.get<QuestsResponse>('/quests', params),
  detail: (id: string) =>
    api.get<QuestView>(`/quests/${encodeURIComponent(id)}`),
  accept: (id: string) =>
    api.post<QuestView>(`/quests/${encodeURIComponent(id)}/accept`, {}),
  claim: (id: string) =>
    api.post<QuestClaimOutcome>(`/quests/${encodeURIComponent(id)}/claim`, {}),
  choose: (id: string, choice: string) =>
    api.post<QuestChooseOutcome>(`/quests/${encodeURIComponent(id)}/choose`, {
      choice,
    }),
  decline: (id: string) =>
    api.post<QuestView>(`/quests/${encodeURIComponent(id)}/decline`, {}),
  track: (id: string, tracked: boolean) =>
    api.post<TrackQuestResult>(`/quests/${encodeURIComponent(id)}/track`, {
      tracked,
    }),
  paths: () => api.get<PathsResponse>('/paths'),
  declarePath: (path: string) =>
    api.post<PathView>('/paths/declare', { path }),
  journal: () => api.get<JournalView>('/journal'),
}

export const armoryApi = {
  status: () => api.get<ArmoryStatusView>('/armory'),
  offers: () => api.get<ArmoryOffersResponse>('/armory/offers'),
  challenges: () => api.get<ArmoryChallengesResponse>('/armory/challenges'),
  history: () => api.get<ArmoryHistoryView>('/armory/history'),
  buyPass: () => api.post<BuyPassResult>('/armory/passes', {}),
  redeem: (offerId: string) =>
    api.post<ArmoryRedeemResult>(
      `/armory/offers/${encodeURIComponent(offerId)}/redeem`,
      {},
    ),
}

export const autoBuyApi = {
  list: () => api.get<AutoBuyRulesResponse>('/me/auto-buy-rules'),
  create: (body: AutoBuyRuleRequest) =>
    api.post<AutoBuyRulesResponse>('/me/auto-buy-rules', body),
  update: (id: string, body: AutoBuyRuleUpdate) =>
    api.patch<AutoBuyRulesResponse>(`/me/auto-buy-rules/${encodeURIComponent(id)}`, body),
  toggle: (id: string, enabled?: boolean) =>
    api.post<AutoBuyRulesResponse>(
      `/me/auto-buy-rules/${encodeURIComponent(id)}/toggle`,
      enabled === undefined ? {} : { enabled },
    ),
  remove: (id: string) =>
    api.del<AutoBuyRulesResponse>(`/me/auto-buy-rules/${encodeURIComponent(id)}`),
}
