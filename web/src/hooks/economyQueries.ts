import { useQuery } from '@tanstack/react-query'

import { economyApi, operatorApi } from '../api/domainApi'
import { queryKeys } from '../api/queryKeys'

export interface EconomyLedgerQuery {
  kind?: string
  wallet?: string
  limit?: number
  cursor?: string
  profileId?: string
}

export function useEconomyLedger(params: EconomyLedgerQuery = {}, enabled = true) {
  const limit = params.limit ?? 50
  return useQuery({
    queryKey: queryKeys.economyLedger('profile', { ...params, limit }),
    queryFn: () =>
      economyApi.ledger({
        limit,
        kind: params.kind,
        wallet: params.wallet,
        cursor: params.cursor,
      }),
    enabled,
    staleTime: 2_000,
  })
}

export function useOperatorEconomyLedger(
  operatorKey: string,
  params: EconomyLedgerQuery = {},
) {
  const limit = params.limit ?? 50
  return useQuery({
    queryKey: queryKeys.economyLedger('operator', { ...params, limit }),
    queryFn: () =>
      operatorApi.economyLedger(operatorKey, {
        limit,
        kind: params.kind,
        wallet: params.wallet,
        cursor: params.cursor,
        profile_id: params.profileId,
      }),
    enabled: Boolean(operatorKey),
    retry: false,
    staleTime: 2_000,
  })
}
