import { useMemo } from 'react'

import type { InventoryItem } from '../../../api/types'
import { useInventory } from '../../../hooks/queries'

export interface OwnedInstance {
  id: string
  locked: boolean
  status: string
  floatMicro: number | null
  wearName: string | null
  valueCents: number
  unlockAtMs: number | null
}

export interface OwnedInventoryState {
  instances: OwnedInstance[]
  availableStack: number | null
  stackItems: InventoryItem[]
  isLoading: boolean
  isError: boolean
  error: unknown
  refetch: () => void
}

/**
 * Selects the active profile's owned inventory rows for a SKU from the
 * inventory endpoint (the API has no SKU filter query; filtering here is a
 * presentation selection only). Locked/listed rows are shown but not sellable.
 */
export function useOwnedInventory(sku: string, enabled: boolean): OwnedInventoryState {
  const { data, isLoading, isError, error, refetch } = useInventory(enabled)
  return useMemo<OwnedInventoryState>(() => {
    const items = enabled ? (data?.items ?? []) : []
    const matching = items.filter((item) => item.sku === sku)
    const instances: OwnedInstance[] = matching
      .filter((item) => item.kind === 'instance')
      .map((item) => ({
        id: item.instance_id ?? item.id,
        locked: item.locked || item.status !== 'available',
        status: item.status,
        floatMicro: item.float_micro,
        wearName: item.wear_name,
        valueCents: item.unit_value_cents,
        unlockAtMs: item.unlock_at_ms,
      }))
    const stackItems = matching.filter((item) => item.kind === 'stack')
    const availableStack = stackItems.length
      ? stackItems
          .filter((item) => !item.locked && item.status === 'available')
          .reduce((sum, item) => sum + item.qty, 0)
      : 0
    return {
      instances,
      availableStack,
      stackItems,
      isLoading: enabled && isLoading,
      isError: enabled && isError,
      error: enabled ? error : null,
      refetch: () => void refetch(),
    }
  }, [enabled, data, isLoading, isError, error, refetch, sku])
}
