/** Credit / inventory-backed lending endpoints. */

import { api } from '../client'
import type {
  CreditActionRequest,
  CreditBorrowRequest,
  CreditBorrowResponse,
  CreditCollateralRequest,
  CreditCollateralResponse,
  CreditHistoryResponse,
  CreditPreviewResponse,
  CreditRatesResponse,
  CreditRepayRequest,
  CreditRepayResponse,
  CreditSummaryResponse,
} from '../types/credit'

export type {
  CreditBorrowRequest,
  CreditBorrowResponse,
  CreditCollateralRequest,
  CreditCollateralResponse,
  CreditRepayRequest,
  CreditRepayResponse,
} from '../types/credit'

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
