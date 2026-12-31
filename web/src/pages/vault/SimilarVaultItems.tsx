import { Link } from 'react-router-dom'

import type { VaultItemSummary } from '../../api/types'
import { useVaultItems } from '../../hooks/vaultQueries'
import { VaultCard } from '../../components/vault/VaultCard'

export function SimilarVaultItems({
  sku,
  category,
  collection,
  watchedSet,
  watchPending,
  onToggleWatch,
  worldTimeMs,
  onQuickBuy,
}: {
  sku: string
  category: string
  collection: string | null
  watchedSet: Set<string>
  watchPending?: string
  onToggleWatch: (sku: string, next: boolean) => void
  worldTimeMs: number
  onQuickBuy: (item: VaultItemSummary, qty?: number) => void
}) {
  const query = useVaultItems({
    category,
    collection: collection ?? undefined,
    per_page: 9,
    sort: 'discount',
  })
  const items = (query.data?.items ?? []).filter((item) => item.sku !== sku).slice(0, 6)
  if (items.length === 0) {
    return null
  }
  return (
    <section aria-label="Similar items" className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-[18px] font-bold tracking-tight text-white">Similar items</h2>
        <Link
          to={`/vault?category=${encodeURIComponent(category)}`}
          className="text-micro font-semibold text-lavender hover:underline"
        >
          View all
        </Link>
      </div>
      <div className="flex gap-2.5 overflow-x-auto pb-2 scrollbar-none">
        {items.map((item) => (
          <div key={item.sku} className="w-[168px] shrink-0 sm:w-[176px]">
            <VaultCard
              item={item}
              watched={watchedSet.has(item.sku)}
              watchPending={watchPending === item.sku}
              onToggleWatch={onToggleWatch}
              worldTimeMs={worldTimeMs}
              onQuickBuy={onQuickBuy}
            />
          </div>
        ))}
      </div>
    </section>
  )
}
