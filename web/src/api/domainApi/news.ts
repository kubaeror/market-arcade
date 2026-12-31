/** News, gazette, wires, regime and float endpoints. */

import { api, type QueryParams } from '../client'
import type {
  FloatResponse,
  GazetteDetailResponse,
  GazetteListResponse,
  NewsDetailResponse,
  NewsListResponse,
  NewsReadResponse,
  RegimeResponse,
  WiresResponse,
} from '../types'

export interface NewsListParams extends QueryParams {
  category?: string
  channel?: string
  section?: string
  sku?: string
  event_id?: string
  rumor?: boolean
  q?: string
  page?: number
  per_page?: number
  limit?: number
}

export const newsApi = {
  list: (params: NewsListParams = {}) => api.get<NewsListResponse>('/news', params),
  detail: (id: string) => api.get<NewsDetailResponse>(`/news/${encodeURIComponent(id)}`),
  markRead: (id: string) =>
    api.post<NewsReadResponse>(`/news/${encodeURIComponent(id)}/read`, {}),
  gazetteList: () => api.get<GazetteListResponse>('/gazette'),
  gazetteIssue: (issue: number | string) =>
    api.get<GazetteDetailResponse>(`/gazette/${encodeURIComponent(String(issue))}`),
  wires: (channel?: string, beforeId?: number, limit = 50) =>
    api.get<WiresResponse>('/wires', { channel, before_id: beforeId, limit }),
  regime: () => api.get<RegimeResponse>('/regime'),
  float: (sku: string) =>
    api.get<FloatResponse>(`/float/${encodeURIComponent(sku)}`),
}
