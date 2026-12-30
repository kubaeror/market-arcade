import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

import { useMarketItems } from '../../hooks/queries'
import { MarketCard } from '../../components/market/MarketCard'
import type { MarketDetailData } from './useMarketDetailPage'

export function SimilarItems({
  detail,
  watchedSet,
  watchPending,
  onToggleWatch,
}: {
  detail: MarketDetailData
  watchedSet: Set<string>
  watchPending?: string
  onToggleWatch: (sku: string, next: boolean) => void
}) {
  const query = useMarketItems(
    {
      category: detail.category,
      collection: detail.collection ?? undefined,
      per_page: 9,
      sort: 'biggest_discount',
    },
    true,
  )
  const items = (query.data?.items ?? []).filter((item) => item.sku !== detail.sku).slice(0, 6)
  if (items.length === 0) {
    return null
  }
  return (
    <section aria-label="Similar items" className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-[18px] font-bold tracking-tight text-white">Similar items</h2>
        <Link
          to={`/market?category=${encodeURIComponent(detail.category)}`}
          className="text-micro font-semibold text-lavender hover:underline"
        >
          View all
        </Link>
      </div>
      <div className="flex gap-2.5 overflow-x-auto pb-2 scrollbar-none">
        {items.map((item) => (
          <div key={item.sku} className="w-[168px] shrink-0 sm:w-[176px]">
            <MarketCard
              item={item}
              watched={watchedSet.has(item.sku)}
              watchPending={watchPending === item.sku}
              onToggleWatch={onToggleWatch}
            />
          </div>
        ))}
      </div>
    </section>
  )
}

export function DetailStat({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-sm font-semibold">{children}</p>
    </div>
  )
}
