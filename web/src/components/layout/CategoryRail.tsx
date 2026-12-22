import { memo, useMemo, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { Flame, Sparkles } from 'lucide-react'

import type { Category } from '../../api/types'
import { cn } from '../../lib/cn'

const CATEGORY_ORDER = [
  'knives',
  'gloves',
  'pistols',
  'rifles',
  'smgs',
  'heavy',
  'stickers',
  'cases_capsules',
  'keys',
  'collectibles',
  'charms',
  'agents',
  'music_kits',
  'pins',
  'patches',
  'graffiti',
]

/** CS.MONEY Trade rail order (unavailable catalog categories are omitted). */
const TRADE_CATEGORY_ORDER = [
  'knives',
  'gloves',
  'pistols',
  'rifles',
  'smgs',
  'charms',
  'agents',
  'stickers',
  'cases_capsules',
  'heavy',
  'keys',
  'music_kits',
  'pins',
  'patches',
  'graffiti',
  'collectibles',
]

const TRADE_CATEGORY_LABELS: Record<string, string> = {
  smgs: 'SMGs',
  cases_capsules: 'Cases & Capsules',
  collectibles: 'Collectibles',
}

function orderIndex(id: string, trade = false): number {
  const order = trade ? TRADE_CATEGORY_ORDER : CATEGORY_ORDER
  const found = order.indexOf(id)
  return found === -1 ? 99 : found
}

/**
 * Compact CS.MONEY-style category rail under the top bar on Market / VAULT730.
 * Selection is synced with URL query params (`category`, `only_discounted` /
 * `only_sale`); the rail remains horizontally scrollable on mobile.
 */
export const CategoryRail = memo(function CategoryRail({
  categories,
  variant,
}: {
  categories: Category[] | undefined
  variant: 'market' | 'vault' | 'trade'
}) {
  const location = useLocation()
  const navigate = useNavigate()
  const params = new URLSearchParams(location.search)
  const activeCategory = params.get('category') ?? ''
  const onSale =
    variant === 'vault'
      ? params.get('only_sale') === '1' || params.get('promo_only') === 'true'
      : params.get('only_discounted') === '1'
  const basePath = variant === 'trade' ? '/trade' : variant === 'vault' ? '/vault' : '/market'
  const sorted = useMemo(
    () =>
      [...(categories ?? [])].sort(
        (a, b) =>
          orderIndex(a.id, variant === 'trade') - orderIndex(b.id, variant === 'trade') ||
          a.order - b.order,
      ),
    [categories, variant],
  )

  const go = (next: { category?: string; sale?: boolean }) => {
    const nextParams = new URLSearchParams(location.search)
    nextParams.delete('category')
    nextParams.delete('categories')
    nextParams.delete('only_discounted')
    nextParams.delete('only_sale')
    nextParams.delete('promo_only')
    nextParams.delete('campaign')
    nextParams.delete('campaign_applied')
    nextParams.delete('page')
    if (variant === 'trade') {
      nextParams.delete('below_steam')
    }
    if (next.category) {
      nextParams.set('category', next.category)
    }
    if (next.sale) {
      nextParams.set(variant === 'vault' ? 'only_sale' : 'only_discounted', '1')
    }
    const search = nextParams.toString()
    navigate({ pathname: basePath, search: search ? `?${search}` : '' })
  }

  return (
    <nav
      data-tour="category-rail"
      aria-label={
        variant === 'trade'
          ? 'Trade categories'
          : variant === 'vault'
            ? 'VAULT730 categories'
            : 'Market categories'
      }
      className="border-b border-line bg-canvas/90 backdrop-blur"
    >
      <div className="mx-auto flex h-10 max-w-[1720px] items-center gap-0.5 overflow-x-auto px-3 scrollbar-none lg:px-5">
        <RailButton active={!activeCategory && !onSale} onClick={() => go({})}>
          <Sparkles className="size-3.5" aria-hidden /> For you
        </RailButton>
        {sorted.map((category) => (
          <RailButton
            key={category.id}
            active={activeCategory === category.id}
            onClick={() => go({ category: category.id })}
          >
            {variant === 'trade'
              ? (TRADE_CATEGORY_LABELS[category.id] ?? category.name)
              : category.name}
          </RailButton>
        ))}
        {variant !== 'trade' && (
          <RailButton active={onSale} onClick={() => go({ sale: true })} className="ml-auto">
            <Flame className="size-3.5" aria-hidden /> On sale
          </RailButton>
        )}
      </div>
    </nav>
  )
})

function RailButton({
  active,
  onClick,
  className,
  children,
}: {
  active: boolean
  onClick: () => void
  className?: string
  children: ReactNode
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={active}
      className={cn(
        'relative inline-flex h-10 shrink-0 items-center gap-1.5 px-2.5 text-xs font-medium whitespace-nowrap transition-colors',
        active ? 'text-white' : 'text-text2 hover:text-white',
        className,
      )}
    >
      {children}
      {active && (
        <span
          aria-hidden
          className="absolute inset-x-2.5 bottom-0 h-0.5 rounded-full bg-lavender"
        />
      )}
    </button>
  )
}
