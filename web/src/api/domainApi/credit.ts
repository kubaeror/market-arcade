/** Credit / inventory-backed lending endpoints. */

import { api } from '../client'
import type {
  CreditActionRequest,
  CreditBorrowResult,
  CreditCollateralResult,
  CreditHistoryResponse,
  CreditPreviewResponse,
  CreditRatesResponse,
  CreditRepayResult,
  CreditSummaryResponse,
} from '../types'

export interface CreditBorrowRequest {
  principal_cents: number
  instance_ids?: string[]
  stacks?: Array<{ sku: string; qty: number }>
}

export interface CreditCollateralRequest {
  instance_ids?: string[]
  stacks?: Array<{ sku: string; qty: number }>
}

export interface CreditRepayRequest {
  amount_cents: number | null
}

export interface CreditBorrowResponse {
  revision: number
  world_time_ms: number
  borrowed: CreditBorrowResult
}

export interface CreditRepayResponse {
  revision: number
  world_time_ms: number
  repaid: CreditRepayResult
}

export interface CreditCollateralResponse {
  revision: number
  world_time_ms: number
  collateral: CreditCollateralResult
}

export const creditApi = {
  summary: () => api.get<CreditSummaryResponse>('/credit'),
  rates: () => api.get<CreditRatesResponse>('/credit/rates'),
  history: () => api.get<CreditHistoryResponse>('/credit/history'),
  preview: (body: CreditActionRequest) =>
    api.post<CreditPreviewResponse>('/credit/preview', body),
  borrow: (body: CreditBorrowRequest) =>
    api.post<CreditBorrowResponse>('/credit/borrow', body),
  repay: (body: CreditRepayRequest) => api.post<CreditRepayResponse>('/credit/repay', body),
  collateralAdd: (body: CreditCollateralRequest) =>
    api.post<CreditCollateralResponse>('/credit/collateral/add', body),
  collateralRemove: (body: CreditCollateralRequest) =>
    api.post<CreditCollateralResponse>('/credit/collateral/remove', body),
}
