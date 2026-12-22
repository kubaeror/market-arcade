import { useMemo } from 'react'
import { useQuery } from '@tanstack/react-query'

import { vaultApi, type VaultIntakeQuery, type VaultItemsParams } from '../api/endpoints'
import { fetchVaultIntakeForSkus } from '../api/vaultIntake'
import { queryKeys } from '../api/queryKeys'

export function useVaultItems(params: VaultItemsParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.vault.items(params),
    queryFn: () => vaultApi.items(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 3_000,
  })
}

export function useVaultItemDetail(sku: string | undefined) {
  return useQuery({
    queryKey: queryKeys.vault.detail(sku ?? ''),
    queryFn: () => vaultApi.detail(sku ?? ''),
    enabled: Boolean(sku),
    staleTime: 2_000,
  })
}

export function useVaultIntake(params: VaultIntakeQuery = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.vault.intake(params),
    queryFn: () => vaultApi.intake(params),
    enabled,
    staleTime: 4_000,
  })
}

/** Fetches intake states for a specific candidate SKU set (chunked/bounded). */
export function useVaultIntakeForSkus(skus: string[], enabled = true) {
  const sorted = useMemo(() => [...new Set(skus)].sort(), [skus])
  return useQuery({
    queryKey: queryKeys.vault.intake({ skus: sorted.join(',') }),
    queryFn: () => fetchVaultIntakeForSkus(sorted),
    enabled: enabled && sorted.length > 0,
    staleTime: 4_000,
  })
}

export function useVaultPromos(enabled = true) {
  return useQuery({
    queryKey: queryKeys.vault.promos,
    queryFn: () => vaultApi.promos(),
    enabled,
    staleTime: 4_000,
  })
}

export function useVaultCampaigns(enabled = true) {
  return useQuery({
    queryKey: queryKeys.vault.campaigns,
    queryFn: () => vaultApi.campaigns(),
    enabled,
    staleTime: 4_000,
  })
}

export function useVaultDeals(limit = 8, enabled = true) {
  return useQuery({
    queryKey: queryKeys.vault.deals(limit),
    queryFn: () => vaultApi.deals(limit),
    enabled,
    staleTime: 4_000,
  })
}
