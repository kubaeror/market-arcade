import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { Newspaper } from 'lucide-react'

import type { NewsArticle } from '../../api/types'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatWorldTime } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  credibilityLabel,
  credibilityTone,
  newsCategoryLabel,
  newsCategoryTone,
} from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { ItemImage } from '../ui/ItemImage'
import { Skeleton } from '../ui/Skeleton'
import { EmptyState } from '../ui/States'

export function NewsHeadlinesPanel({
  articles,
  loading,
  hasData,
  total,
  onOpenArticle,
}: {
  articles: NewsArticle[]
  loading: boolean
  hasData: boolean
  total: number
  onOpenArticle: (id: string) => void
}) {
  const thumbSkus = useMemo(() => {
    const set = new Set<string>()
    for (const article of articles) {
      const sku = article.featured_items[0] ?? article.related_skus[0]
      if (sku) set.add(sku)
    }
    return [...set]
  }, [articles])
  const thumbLookup = useSkuLookup(thumbSkus)

  return (
    <Panel
      title="Latest headlines"
      subtitle="Generated deterministically from world data, tape prints, events and rumors"
      icon={<Newspaper className="size-4" aria-hidden />}
      tone="lavender"
      action={
        hasData ? <span className="num text-[11px] text-text3">{total} stories</span> : undefined
      }
    >
      {loading ? (
        <div className="grid gap-3 sm:grid-cols-2">
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-40 rounded-card" />
          ))}
        </div>
      ) : articles.length === 0 ? (
        <EmptyState
          icon={<Newspaper className="size-5" />}
          title="The newsroom is warming up"
          description="Stories are written from real world data as ticks, big prints, macro events, rumors and Armory rotations happen. Check the world calendar for what is coming next."
          action={
            <Link to="/news?tab=calendar" className="text-xs font-semibold text-lavender-dim hover:underline">
              Open calendar
            </Link>
          }
        />
      ) : (
        <div className="grid gap-3 sm:grid-cols-2">
          {articles.map((article) => {
            const thumbSku = article.featured_items[0] ?? article.related_skus[0]
            const thumb = thumbSku ? thumbLookup.get(thumbSku) : undefined
            return (
              <button
                key={article.id}
                type="button"
                onClick={() => onOpenArticle(article.id)}
                className="group flex flex-col overflow-hidden rounded-card border border-line bg-bg/35 text-left transition-all hover:-translate-y-0.5 hover:border-line-strong hover:shadow-pop"
              >
                <div className="relative flex h-24 items-center justify-between overflow-hidden border-b border-line bg-gradient-to-br from-raised/80 via-bg to-surface px-3.5">
                  <div
                    aria-hidden
                    className="pointer-events-none absolute inset-0 opacity-40"
                    style={{
                      background:
                        article.category === 'vault'
                          ? 'radial-gradient(70% 120% at 10% 0%, rgba(128,108,245,0.35), transparent 65%)'
                          : article.category === 'whale_watch'
                            ? 'radial-gradient(70% 120% at 10% 0%, rgba(183,167,255,0.35), transparent 65%)'
                            : 'radial-gradient(70% 120% at 10% 0%, rgba(183,167,255,0.3), transparent 65%)',
                    }}
                  />
                  <div className="relative z-10 flex flex-wrap items-center gap-1.5">
                    <Badge tone={newsCategoryTone(article.category)}>
                      {newsCategoryLabel(article.category)}
                    </Badge>
                    {article.is_rumor && (
                      <Badge tone={credibilityTone(article.credibility)}>
                        Rumour · {credibilityLabel(article.credibility)}
                      </Badge>
                    )}
                  </div>
                  {thumb && (
                    <ItemImage
                      image={thumb.image}
                      alt={itemDisplayName({ name: thumb.name, base_name: thumb.base_name, sku: thumb.sku })}
                      className="relative z-10 size-16 shrink-0 rounded-lg"
                    />
                  )}
                </div>
                <div className="flex flex-1 flex-col p-3.5">
                  <h3 className="font-display text-sm leading-snug font-semibold text-text group-hover:text-lavender-dim">
                    {article.headline}
                  </h3>
                  <p className="mt-1 line-clamp-2 text-[11px] leading-relaxed text-text2">
                    {article.lead}
                  </p>
                  <div className="mt-auto flex items-center justify-between gap-2 pt-2.5 text-[10px] text-text3">
                    <span className="truncate">{article.author || 'VAULT730 Desk'}</span>
                    <span className="num shrink-0">{formatWorldTime(article.world_time_ms)}</span>
                  </div>
                </div>
              </button>
            )
          })}
        </div>
      )}
    </Panel>
  )
}
