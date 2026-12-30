import type { QueryClient } from '@tanstack/react-query'

import { queryKeys } from '../api/queryKeys'

/** Invalidate server state touched by VAULT730 purchases, buybacks and cart ops. */
export function invalidateVaultCommerce(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.vault.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.tapeRoot })
}

/** Invalidate server state touched by inventory moves, lockers and rules. */
export function invalidateInventoryState(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
}

/** Invalidate after container opens, trade-ups, sticker craft/scrape and certification. */
export function invalidateItemSystems(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.market.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.vault.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.pedigreeRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.tapeRoot })
}

/** Invalidate secondary venues after Exchange, Wanted, Quiet or Lot House mutations. */
export function invalidateVenues(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.exchange })
  void queryClient.invalidateQueries({ queryKey: queryKeys.wanted })
  void queryClient.invalidateQueries({ queryKey: queryKeys.quiet })
  void queryClient.invalidateQueries({ queryKey: queryKeys.lots })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.tapeRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.quests })
}

/** Invalidate server state after a Vault Shop trade executes. */
export function invalidateShopTrade(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.exchangeShopRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.exchange })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.vault.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.tapeRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.pedigreeRoot })
}

/** Invalidate progression + contacts after quest/path/journal/trust mutations. */
export function invalidateProgression(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.quests })
  void queryClient.invalidateQueries({ queryKey: queryKeys.paths })
  void queryClient.invalidateQueries({ queryKey: queryKeys.journal })
  void queryClient.invalidateQueries({ queryKey: queryKeys.contacts })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.armory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
}

/** Invalidate Armory state after pass purchases and redemptions. */
export function invalidateArmory(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.armory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.quests })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
}

/** Invalidate server state touched by Games Arcade mutations. */
export function invalidateGames(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: queryKeys.games.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.vault.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.market.all })
  void queryClient.invalidateQueries({ queryKey: queryKeys.portfolioHistory })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.tapeRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.wanted })
}
