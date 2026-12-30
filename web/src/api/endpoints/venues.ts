/** Booms, wanted ads, quiet deals and lots endpoints. */

import { api } from '../client'
import type {
  BoomsOverviewResponse,
  BundlePreview,
  CreateAuctionRequest,
  CreateBundleRequest,
  LotView,
  LotsResponse,
  MyLotsResponse,
  QuietCounterpartiesResponse,
  QuietDeal,
  QuietDealRequest,
  QuietDealsResponse,
  QuietExposureView,
  QuietHistoryResponse,
  QuietIndicationRequest,
  QuietIndicationsResponse,
  QuietQuotePreview,
  QuietRequest,
  WantedAd,
  WantedAdRequest,
  WantedAdsResponse,
  WantedFulfillRequest,
  WantedFulfillResult,
  WantedMatchesResponse,
} from '../types'

export const boomsApi = {
  overview: (limit = 12) => api.get<BoomsOverviewResponse>('/booms', { limit }),
}

export const wantedApi = {
  list: (
    params: {
      status?: string
      sku?: string
      base_id?: string
      poster?: string
      for_you?: boolean
      mine?: boolean
    } = {},
  ) => api.get<WantedAdsResponse>('/wanted', params),
  my: (params: { status?: string } = {}) => api.get<WantedAdsResponse>('/wanted/my', params),
  detail: (id: string) =>
    api.get<{ ad: WantedAdsResponse['items'][number]; revision: number; world_time_ms: number }>(
      `/wanted/${encodeURIComponent(id)}`,
    ),
  matches: (id: string) =>
    api.get<WantedMatchesResponse>(`/wanted/${encodeURIComponent(id)}/matches`),
  create: (body: WantedAdRequest) =>
    api.post<WantedAd>('/wanted', body),
  fulfill: (id: string, body: WantedFulfillRequest) =>
    api.post<WantedFulfillResult>(
      `/wanted/${encodeURIComponent(id)}/fulfill`,
      body,
    ),
  cancel: (id: string) =>
    api.post<WantedAd>(`/wanted/${encodeURIComponent(id)}/cancel`, {}),
}

export const quietApi = {
  indications: () => api.get<QuietIndicationsResponse>('/quiet/indications'),
  counterparties: () => api.get<QuietCounterpartiesResponse>('/quiet/counterparties'),
  exposure: () => api.get<QuietExposureView>('/quiet/exposure'),
  history: () => api.get<QuietHistoryResponse>('/quiet/history'),
  deals: (status?: string) =>
    api.get<QuietDealsResponse>('/quiet/deals', status ? { status } : {}),
  deal: (id: string) =>
    api.get<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}`),
  quote: (body: QuietRequest) =>
    api.post<QuietQuotePreview>('/quiet/quote', body),
  execute: (body: QuietRequest) =>
    api.post<QuietDeal>('/quiet/execute', body),
  offer: (body: QuietDealRequest) =>
    api.post<QuietDeal>('/quiet/offers', body),
  acceptDeal: (id: string) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/accept`, {}),
  declineDeal: (id: string, reason?: string) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/decline`, {
      reason: reason ?? null,
    }),
  cancelDeal: (id: string) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/cancel`, {}),
  counterDeal: (id: string, body: QuietDealRequest) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/counter`, body),
  indicationQuote: (body: QuietIndicationRequest) =>
    api.post<QuietQuotePreview>('/quiet/quote', body),
  indicationExecute: (body: QuietIndicationRequest) =>
    api.post<QuietDeal>('/quiet/execute', body),
}

export const lotsApi = {
  list: (
    params: {
      kind?: string
      status?: string
      owner?: string
      watching?: boolean
      search?: string
    } = {},
  ) => api.get<LotsResponse>('/lots', params),
  detail: (id: string) =>
    api.get<LotView>(`/lots/${encodeURIComponent(id)}`),
  previewBundle: (body: Partial<CreateBundleRequest> & Pick<CreateBundleRequest, 'instances' | 'stacks'>) =>
    api.post<BundlePreview>('/lots/preview', body),
  createBundle: (body: CreateBundleRequest) =>
    api.post<LotView>('/lots/bundles', body),
  createAuction: (body: CreateAuctionRequest) =>
    api.post<LotView>('/lots/auctions', body),
  placeBid: (id: string, amountCents: number) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/bids`, {
      amount_cents: amountCents,
    }),
  buyNow: (id: string) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/buy-now`, {}),
  cancel: (id: string) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/cancel`, {}),
  watch: (id: string, watching: boolean) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/watch`, { watching }),
  my: () => api.get<MyLotsResponse>('/lots/my'),
}
