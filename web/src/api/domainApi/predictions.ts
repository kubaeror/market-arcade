/** Prediction market endpoints. */

import { api, type QueryParams } from '../client'
import type {
  PredictionDetailResponse,
  PredictionHistoryResponse,
  PredictionPositionsResponse,
  PredictionsResponse,
  PredictionTradePreviewResponse,
  PredictionTradeRequest,
  PredictionTradeResponse,
} from '../types'

export const predictionsApi = {
  list: (status?: string, pagination: QueryParams = {}) =>
    api.get<PredictionsResponse>('/predictions', {
      ...(status && status !== 'all' ? { status } : {}),
      ...pagination,
    }),
  detail: (id: string) =>
    api.get<PredictionDetailResponse>(`/predictions/${encodeURIComponent(id)}`),
  history: (id: string, pagination: QueryParams = {}) =>
    api.get<PredictionHistoryResponse>(
      `/predictions/${encodeURIComponent(id)}/history`,
      pagination,
    ),
  positions: (pagination: QueryParams = {}) =>
    api.get<PredictionPositionsResponse>('/predictions/positions', pagination),
  previewTrade: (body: PredictionTradeRequest) =>
    api.post<PredictionTradePreviewResponse>('/predictions/trade/preview', body),
  trade: (body: PredictionTradeRequest) =>
    api.post<PredictionTradeResponse>('/predictions/trade', body),
}
