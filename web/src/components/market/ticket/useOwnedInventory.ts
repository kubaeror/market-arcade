import { useMemo } from 'react'

import type { InventoryItem } from '../../../api/types'
import { useInventory } from '../../../hooks/queries'
import {
  isAvailableForMarket,
  isListedOrEscrowed,
  isLockedForMarket,
  lockAriaLabel as lockAriaFor,
  lockBlockedReason,
  lockShortLabel,
  lockStatusLabel,
} from '../../../lib/locks'

export interface OwnedInstance {
  id: string
  /** Catalog display name for accessible labels. */
  name?: string
  /** True when Market actions are blocked (Market lock or listed/escrowed). */
  locked: boolean
  status: string
  floatMicro: number | null
  wearName: string | null
  valueCents: number
  unlockAtMs: number | null
  /** Lock badge copy for either platform (non-blocking Vault/Trade lock shown too). */
  lockLabel: string | null
  /** Why Market selection is blocked, when it is. */
  blockedReason: string | null
  lockAriaLabel: string | null
}

export interface OwnedInventoryState {
  instances: OwnedInstance[]
  availableStack: number | null
  /** Market-lock/list/escrow reason when every owned stack unit is blocked. */
  stackBlockedReason: string | null
  stackItems: InventoryItem[]
  isLoading: boolean
  isError: boolean
  error: unknown
  refetch: () => void
}

/**
 * Selects the active profile's owned inventory rows for a SKU from the
 * inventory endpoint (the API has no SKU filter query; filtering here is a
 * presentation selection only). Rows locked on Market (or listed/escrowed)
 * are shown but not sellable; rows locked only on Vault/Trade stay selectable
 * on Market with an informational badge.
 */
export function useOwnedInventory(
  sku: string,
  enabled: boolean,
  worldTimeMs = 0,
): OwnedInventoryState {
  const { data, isLoading, isError, error, refetch } = useInventory(enabled)
  return useMemo<OwnedInventoryState>(() => {
    const items = enabled ? (data?.items ?? []) : []
    const matching = items.filter((item) => item.sku === sku)
    const instances: OwnedInstance[] = matching
      .filter((item) => item.kind === 'instance')
      .map((item) => {
        const listed = isListedOrEscrowed(item)
        const marketLocked = !isAvailableForMarket(item, worldTimeMs)
        return {
          id: item.instance_id ?? item.id,
          name: item.name,
          locked: marketLocked,
          status: item.status,
          floatMicro: item.float_micro,
          wearName: item.wear_name,
          valueCents: item.unit_value_cents,
          unlockAtMs: item.unlock_at_ms,
          lockLabel: lockShortLabel(item, worldTimeMs),
          blockedReason: marketLocked
            ? listed
              ? 'Listed in open order'
              : lockBlockedReason(item, 'market', worldTimeMs)
            : null,
          lockAriaLabel: lockAriaFor(item, worldTimeMs),
        }
      })
    const stackItems = matching.filter((item) => item.kind === 'stack')
    const availableStack = stackItems.length
      ? stackItems
          .filter((item) => isAvailableForMarket(item, worldTimeMs))
          .reduce((sum, item) => sum + item.qty, 0)
      : 0
    const blockedStackItems = stackItems.filter(
      (item) => !isAvailableForMarket(item, worldTimeMs),
    )
    const lockedStackItem = blockedStackItems.find((item) =>
      isLockedForMarket(item, worldTimeMs),
    )
    const stackBlockedReason =
      stackItems.length > 0 && availableStack === 0
        ? blockedStackItems.some(isListedOrEscrowed)
          ? 'Listed in open order'
          : lockedStackItem
            ? (lockStatusLabel(lockedStackItem, worldTimeMs) ?? 'Locked on Market')
            : null
        : null
    return {
      instances,
      availableStack,
      stackBlockedReason,
      stackItems,
      isLoading: enabled && isLoading,
      isError: enabled && isError,
      error: enabled ? error : null,
      refetch: () => void refetch(),
    }
  }, [enabled, data, isLoading, isError, error, refetch, sku, worldTimeMs])
}
