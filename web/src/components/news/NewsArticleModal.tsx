import { useEffect, useRef } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, Newspaper, PlayCircle, Sparkles } from 'lucide-react'

import { useNewsDetail, useMarkNewsRead } from '../../hooks/newsQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  credibilityLabel,
  credibilityTone,
  newsCategoryLabel,
  newsCategoryTone,
  splitPlainTextParagraphs,
} from '../../lib/news'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { SkeletonRows } from '../ui/Skeleton'
import { Sparkline } from '../ui/Sparkline'
import { ErrorState } from '../ui/States'

export function NewsArticleModal({
  articleId,
  onClose,
}: {
  articleId: string | null
  onClose: () => void
}) {
  const detailQuery = useNewsDetail(articleId)
  const markRead = useMarkNewsRead()
  const markArticleRead = markRead.mutate
  const markedRef = useRef<string | null>(null)
  const article = detailQuery.data
  const relatedSkus = article?.related_skus ?? []
  const featuredSkus = article?.featured_items ?? []
  const lookup = useSkuLookup([...relatedSkus, ...featuredSkus])

  useEffect(() => {
    if (!article || markedRef.current === article.id) {
      return
    }
    markedRef.current = article.id
    markArticleRead(article.id)
  }, [article, markArticleRead])

  useEffect(() => {
    if (!articleId) {
      markedRef.current = null
    }
  }, [articleId])

  const firstSku = relatedSkus[0]
  const replayLink = firstSku
    ? `/replay?sku=${encodeURIComponent(firstSku)}&at=${article?.world_time_ms ?? 0}&article=${encodeURIComponent(article?.id ?? '')}`
    : article?.event_id
      ? `/replay?article=${encodeURIComponent(article.id)}`
      : null

  return (
    <Modal
      open={Boolean(articleId)}
      onClose={onClose}
      size="lg"
      title={
        article ? (
          <span className="flex flex-wrap items-center gap-2">
            <Badge tone={newsCategoryTone(article.category)}>
              {newsCategoryLabel(article.category)}
            </Badge>
            {article.is_rumor && (
              <Badge tone={credibilityTone(article.credibility)}>
                Rumour · {credibilityLabel(article.credibility)}
                {article.credibility_bps != null
                  ? ` ${formatPercentBps(article.credibility_bps, { signed: false, decimals: 0 })}`
                  : ''}
              </Badge>
            )}
            <span className="text-micro font-normal text-text3">
              {formatWorldTime(article.world_time_ms)}
            </span>
          </span>
        ) : (
          'Article'
        )
      }
      footer={
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-3 text-xs">
            {replayLink && (
              <Link
                to={replayLink}
                onClick={onClose}
                className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline"
              >
                <PlayCircle className="size-4" aria-hidden /> Watch replay
              </Link>
            )}
            <Link
              to="/news?tab=tape"
              onClick={onClose}
              className="inline-flex items-center gap-1 text-text2 hover:text-text"
            >
              Global Tape
            </Link>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="inline-flex h-9 items-center rounded-control border border-line-strong bg-raised px-4 font-display text-xs font-semibold text-text hover:bg-raised2"
          >
            Close
          </button>
        </div>
      }
    >
      {detailQuery.isLoading && !article ? (
        <SkeletonRows rows={8} label="Loading article…" />
      ) : detailQuery.isError || !article ? (
        <ErrorState
          error={detailQuery.error ?? new Error('Article unavailable')}
          title="Article unavailable"
          onRetry={() => void detailQuery.refetch()}
          compact
        />
      ) : (
        <article className="space-y-4">
          <header>
            <h1 className="font-display text-xl leading-snug font-bold tracking-tight text-text sm:text-2xl">
              {article.headline}
            </h1>
            <div className="mt-2 flex flex-wrap items-center gap-2 text-micro text-text3">
              <span
                className="flex size-6 items-center justify-center rounded-full text-micro font-bold text-white"
                style={{ backgroundColor: article.author_color || 'var(--color-purple)' }}
                aria-hidden
              >
                {article.author_initials || 'VA'}
              </span>
              <span className="font-medium text-text2">{article.author || 'VAULT730 Desk'}</span>
              <span>·</span>
              <span className="num">{formatWorldTime(article.world_time_ms)}</span>
              {article.channel && (
                <>
                  <span>·</span>
                  <span className="uppercase">{humanizeKey(article.channel)}</span>
                </>
              )}
              {article.gazette_issue != null && (
                <Badge tone="lavender">Gazette #{article.gazette_issue}</Badge>
              )}
            </div>
          </header>

          {article.lead && (
            <p className="rounded-card border border-line bg-bg/45 px-3.5 py-3 font-display text-sm leading-relaxed font-medium text-text">
              {article.lead}
            </p>
          )}

          <div className="space-y-3 text-sm leading-relaxed text-text2">
            {splitPlainTextParagraphs(article.body).map((paragraph, index) => (
              <p key={index}>{paragraph}</p>
            ))}
            {splitPlainTextParagraphs(article.body).length === 0 && (
              <p className="text-xs text-text3">No further body text was filed for this story.</p>
            )}
          </div>

          {relatedSkus.length > 0 && (
            <section aria-label="Related items" className="rounded-card border border-line bg-bg/40 p-3">
              <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                <Newspaper className="size-3.5" aria-hidden /> Related items
              </p>
              <div className="grid gap-2 sm:grid-cols-2">
                {relatedSkus.map((sku) => {
                  const detail = lookup.get(sku)
                  const spark = detail?.sparkline ?? []
                  const displayName = itemDisplayName({ name: detail?.name, sku })
                  return (
                    <div
                      key={sku}
                      className="flex items-center gap-2.5 rounded-lg border border-line bg-surface/70 p-2"
                    >
                      <ItemImage
                        image={detail?.image}
                        alt={displayName}
                        className="size-11 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                      />
                      <div className="min-w-0 flex-1">
                        <Link
                          to={`/market/${encodeURIComponent(sku)}`}
                          className="block truncate font-display text-micro font-semibold text-text hover:text-lavender-dim"
                          title={`${displayName} · ${sku}`}
                        >
                          {displayName}
                        </Link>
                        <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-micro text-text3">
                          {detail && (
                            <>
                              <span className="num text-text2">{formatUsd(detail.reference_price_cents)}</span>
                              {detail.change_24h_bps != null && (
                                <span
                                  className={cn(
                                    'num',
                                    detail.change_24h_bps >= 0 ? 'text-profit' : 'text-loss',
                                  )}
                                >
                                  {formatPercentBps(detail.change_24h_bps)}
                                </span>
                              )}
                            </>
                          )}
                          {spark.length > 1 && (
                            <Sparkline
                              data={spark}
                              width={56}
                              height={18}
                              className="h-4 w-14"
                              ariaLabel={`${displayName} price trend`}
                            />
                          )}
                        </div>
                        <div className="mt-1 flex flex-wrap gap-1.5 text-micro">
                          <Link to={`/market/${encodeURIComponent(sku)}`} className="text-lavender-dim hover:underline">
                            Trade on Market
                          </Link>
                          <Link to={`/vault/${encodeURIComponent(sku)}`} className="text-lavender hover:underline">
                            VAULT730
                          </Link>
                        </div>
                      </div>
                    </div>
                  )
                })}
              </div>
            </section>
          )}

          {featuredSkus.length > 0 && (
            <section aria-label="Featured items" className="rounded-card border border-line bg-bg/40 p-3">
              <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                <Sparkles className="size-3.5 text-lavender" aria-hidden /> Featured items
              </p>
              <div className="flex flex-wrap gap-2">
                {featuredSkus.map((sku) => {
                  const detail = lookup.get(sku)
                  const displayName = itemDisplayName({ name: detail?.name, sku })
                  return (
                    <Link
                      key={sku}
                      to={`/market/${encodeURIComponent(sku)}`}
                      className="inline-flex items-center gap-1.5 rounded-full border border-line bg-surface px-2 py-1 text-micro text-text2 hover:border-lavender/40 hover:text-lavender"
                      title={`${displayName} · ${sku}`}
                    >
                      <ItemImage
                        image={detail?.image}
                        alt={displayName}
                        className="size-5 rounded-full"
                      />
                      {displayName}
                      <ArrowRight className="size-3" aria-hidden />
                    </Link>
                  )
                })}
              </div>
            </section>
          )}
        </article>
      )}
    </Modal>
  )
}
