/** Operator / admin endpoints. */

import { request, type QueryParams } from '../client'
import type {
  EconomyLedgerResponse,
  OperatorCodesResponse,
  OperatorCreateCodeRequest,
  OperatorCreateCodeResponse,
  OperatorDeleteProfileResponse,
  OperatorEconomyMetricsResponse,
  OperatorEconomyPauseRequest,
  OperatorEconomyPauseResponse,
  OperatorEconomyPopulationRequest,
  OperatorEconomyPopulationResponse,
  OperatorEconomyStepRequest,
  OperatorEconomyStepResponse,
  OperatorProfilesResponse,
  OperatorResetWorldResponse,
  OperatorRetireProfileResponse,
  OperatorRevokeCodeResponse,
  OperatorWorldResponse,
} from '../types'

export interface EconomyLedgerParams extends QueryParams {
  limit?: number
  cursor?: string
  kind?: string
  wallet?: string
  profile_id?: string
}

export const operatorApi = {
  codes: (key: string) =>
    request<OperatorCodesResponse>('/operator/codes', { headers: operatorHeaders(key) }),
  createCode: (key: string, body: OperatorCreateCodeRequest) =>
    request<OperatorCreateCodeResponse>('/operator/codes', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  revokeCode: (key: string, code: string) =>
    request<OperatorRevokeCodeResponse>(`/operator/codes/${encodeURIComponent(code)}/revoke`, {
      method: 'POST',
      body: {},
      headers: operatorHeaders(key),
    }),
  profiles: (key: string) =>
    request<OperatorProfilesResponse>('/operator/profiles', {
      headers: operatorHeaders(key),
    }),
  retireProfile: (key: string, id: string) =>
    request<OperatorRetireProfileResponse>(
      `/operator/profiles/${encodeURIComponent(id)}/retire`,
      { method: 'POST', body: {}, headers: operatorHeaders(key) },
    ),
  deleteProfile: (key: string, id: string, confirmName: string) =>
    request<OperatorDeleteProfileResponse>(
      `/operator/profiles/${encodeURIComponent(id)}/delete`,
      {
        method: 'POST',
        body: { confirm_name: confirmName },
        headers: operatorHeaders(key),
      },
    ),
  world: (key: string) =>
    request<OperatorWorldResponse>('/operator/world', {
      headers: operatorHeaders(key),
    }),
  resetWorld: (key: string, body: { confirm: string; seed?: number }) =>
    request<OperatorResetWorldResponse>('/operator/world/reset', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  economyMetrics: (key: string) =>
    request<OperatorEconomyMetricsResponse>('/operator/economy/metrics', {
      headers: operatorHeaders(key),
    }),
  economyLedger: (key: string, params: EconomyLedgerParams = {}) =>
    request<EconomyLedgerResponse>('/operator/economy/ledger', {
      headers: operatorHeaders(key),
      query: params,
    }),
  pauseEconomy: (key: string, body: OperatorEconomyPauseRequest) =>
    request<OperatorEconomyPauseResponse>('/operator/economy/pause', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  stepEconomy: (key: string, body: OperatorEconomyStepRequest) =>
    request<OperatorEconomyStepResponse>('/operator/economy/step', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  populationControl: (key: string, body: OperatorEconomyPopulationRequest) =>
    request<OperatorEconomyPopulationResponse>('/operator/economy/population', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
}

function operatorHeaders(key: string): Record<string, string> {
  return { Authorization: `Bearer ${key}` }
}
