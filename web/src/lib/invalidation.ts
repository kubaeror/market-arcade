import type { QueryClient } from '@tanstack/react-query'

import { queryKeys } from '../api/queryKeys'

/** Invalidate server state touched by VAULT730 purchases, buybacks and cart ops. */
export function invalidateVaultCommerce(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: ['vault'] })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: ['tape'] })
}

/** Invalidate server state touched by inventory moves, lockers and rules. */
export function invalidateInventoryState(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
}

/** Invalidate after container opens, trade-ups, sticker craft and certification. */
export function invalidateItemSystems(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: ['vault'] })
  void queryClient.invalidateQueries({ queryKey: ['pedigree'] })
  void queryClient.invalidateQueries({ queryKey: ['tape'] })
}
