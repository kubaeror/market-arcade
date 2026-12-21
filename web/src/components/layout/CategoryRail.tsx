import type { ReactNode } from 'react'
import { Sparkles, Tag } from 'lucide-react'
import { useLocation, useNavigate } from 'react-router-dom'

import type { Category } from '../../api/types'
import { cn } from '../../lib/cn'

/**
 * Storefront category rail under the top bar on Market / VAULT730 (§13.2).
 * Market selection is synced with URL query params (`category` / `only_discounted`).
 */
export function CategoryRail({
  categories,
  variant,
}: {
  categories: Category[] | undefined
  variant: 'market' | 'vault'
}) {
  const location = useLocation()
  const navigate = useNavigate()
  const params = new URLSearchParams(location.search)
  const activeCategory = params.get('category') ?? ''
  const onSale = params.get('only_discounted') === '1'

  const sorted = [...(categories ?? [])].sort((a, b) => a.order - b.order)

  const goMarket = (next: { category?: string; sale?: boolean }) => {
    const nextParams = new URLSearchParams(location.search)
    nextParams.delete('category')
    nextParams.delete('only_discounted')
    nextParams.delete('page')
    if (next.category) {
      nextParams.set('category', next.category)
    }
    if (next.sale) {
      nextParams.set('only_discounted', '1')
    }
    const search = nextParams.toString()
    navigate({ pathname: '/market', search: search ? `?${search}` : '' })
  }

  const goVault = (next: { category?: string; sale?: boolean }) => {
    const nextParams = new URLSearchParams(location.search)
    nextParams.delete('category')
    nextParams.delete('only_discounted')
    if (next.category) {
      nextParams.set('category', next.category)
    }
    if (next.sale) {
      nextParams.set('only_discounted', '1')
    }
    const search = nextParams.toString()
    navigate({ pathname: '/vault730', search: search ? `?${search}` : '' })
  }

  if (variant === 'vault') {
    return (
      <nav
        aria-label="VAULT730 categories"
        className="border-b border-line bg-surface/80 backdrop-blur"
      >
        <div className="mx-auto flex h-11 max-w-[1720px] items-center gap-1 overflow-x-auto px-4 scrollbar-none lg:px-6">
          <RailLink to={{ pathname: '/vault730' }} active={!activeCategory && !onSale} tone="gold">
            <Sparkles className="size-3.5" aria-hidden /> For you
          </RailLink>
          {sorted.map((category) => (
            <button
              key={category.id}
              type="button"
              onClick={() => goVault({ category: category.id })}
              className={cn(
                'shrink-0 rounded-lg px-2.5 py-1.5 text-xs font-medium whitespace-nowrap transition-colors',
                activeCategory === category.id
                  ? 'bg-gold/12 text-gold'
                  : 'text-text2 hover:bg-white/5 hover:text-text',
              )}
            >
              {category.name}
            </button>
          ))}
          <button
            type="button"
            onClick={() => goVault({ sale: true })}
            className={cn(
              'ml-auto inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-semibold whitespace-nowrap transition-colors',
              onSale ? 'bg-gold/12 text-gold' : 'text-gold/80 hover:bg-gold/10 hover:text-gold',
            )}
          >
            <Tag className="size-3.5" aria-hidden /> On sale
          </button>
        </div>
      </nav>
    )
  }

  return (
    <nav aria-label="Market categories" className="border-b border-line bg-surface/80 backdrop-blur">
      <div className="mx-auto flex h-11 max-w-[1720px] items-center gap-1 overflow-x-auto px-4 scrollbar-none lg:px-6">
        <button
          type="button"
          onClick={() => goMarket({})}
          className={cn(
            'inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-semibold whitespace-nowrap transition-colors',
            !activeCategory && !onSale
              ? 'bg-cyan/12 text-cyan'
              : 'text-text2 hover:bg-white/5 hover:text-text',
          )}
        >
          <Sparkles className="size-3.5" aria-hidden /> For you
        </button>
        {sorted.map((category) => (
          <button
            key={category.id}
            type="button"
            onClick={() => goMarket({ category: category.id })}
            className={cn(
              'shrink-0 rounded-lg px-2.5 py-1.5 text-xs font-medium whitespace-nowrap transition-colors',
              activeCategory === category.id
                ? 'bg-cyan/12 text-cyan'
                : 'text-text2 hover:bg-white/5 hover:text-text',
            )}
          >
            {category.name}
          </button>
        ))}
        <button
          type="button"
          onClick={() => goMarket({ sale: true })}
          className={cn(
            'ml-auto inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-semibold whitespace-nowrap transition-colors',
            onSale ? 'bg-gold/15 text-gold' : 'text-gold/85 hover:bg-gold/10 hover:text-gold',
          )}
        >
          <Tag className="size-3.5" aria-hidden /> On sale
        </button>
      </div>
    </nav>
  )
}

function RailLink({
  to,
  active,
  tone,
  children,
}: {
  to: { pathname: string; search?: string }
  active: boolean
  tone: 'gold'
  children: ReactNode
}) {
  const navigate = useNavigate()
  return (
    <button
      type="button"
      onClick={() => navigate(to)}
      className={cn(
        'inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-semibold whitespace-nowrap transition-colors',
        active
          ? tone === 'gold'
            ? 'bg-gold/12 text-gold'
            : 'bg-cyan/12 text-cyan'
          : 'text-text2 hover:bg-white/5 hover:text-text',
      )}
    >
      {children}
    </button>
  )
}
