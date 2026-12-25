import { useMemo } from 'react'
import { ArrowRight, BookOpen, CalendarClock, Newspaper, Sparkles } from 'lucide-react'

import { useGazetteIssue, useGazetteList } from '../../hooks/newsQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatWorldTime } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { GazetteReader } from './GazetteReader'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'

export interface GazetteTabProps {
  issueNumber: number | null
  onSelectIssue: (issue: number | null) => void
  onOpenArticle: (id: string) => void
}

export function GazetteTab({
  issueNumber,
  onSelectIssue,
  onOpenArticle,
}: GazetteTabProps) {
  const listQuery = useGazetteList()
  const issueQuery = useGazetteIssue(issueNumber, issueNumber != null)
  const list = listQuery.data
  const featuredSkus = useMemo(() => {
    const set = new Set<string>()
    for (const issue of list?.items ?? []) {
      for (const sku of issue.featured_items) {
        set.add(sku)
      }
    }
    return [...set].slice(0, 24)
  }, [list?.items])
  const lookup = useSkuLookup(featuredSkus)

  if (issueNumber != null) {
    if (issueQuery.isLoading && !issueQuery.data) {
      return (
        <div className="panel-surface p-4">
          <SkeletonRows rows={10} label="Loading gazette…" />
        </div>
      )
    }
    if (issueQuery.isError || !issueQuery.data) {
      return (
        <div className="space-y-3">
          <Button variant="secondary" size="sm" onClick={() => onSelectIssue(null)}>
            All issues
          </Button>
          <ErrorState
            error={issueQuery.error ?? new Error('Gazette issue unavailable')}
            title="Gazette issue unavailable"
            onRetry={() => void issueQuery.refetch()}
          />
        </div>
      )
    }
    return (
      <GazetteReader
        issue={issueQuery.data}
        onBack={() => onSelectIssue(null)}
        onOpenArticle={onOpenArticle}
      />
    )
  }

  if (listQuery.isLoading && !list) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} label="Loading gazette articles…" />
      </div>
    )
  }
  if (listQuery.isError && !list) {
    return (
      <ErrorState
        error={listQuery.error}
        title="Gazette archive unavailable"
        onRetry={() => void listQuery.refetch()}
      />
    )
  }
  if (!list) {
    return null
  }

  const current = list.current
  return (
    <div className="space-y-4">
      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
              <BookOpen className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">The Vault Gazette archive</h2>
              <p className="text-micro text-text3">
                Weekly newspaper of the simulated economy — published at every week boundary and
                archived for {list.items.length + 1} issue{list.items.length === 0 ? '' : 's'}.
              </p>
            </div>
          </div>
          <Badge tone="lavender" mono>
            {list.items.length} archived
          </Badge>
        </header>

        <div className="grid gap-3 p-4 md:grid-cols-2 xl:grid-cols-3">
          <button
            type="button"
            onClick={() => onSelectIssue(current.issue_number)}
            className="group relative flex min-h-[220px] flex-col overflow-hidden rounded-card border border-lavender/35 bg-gradient-to-br from-surface via-bg to-canvas p-4 text-left shadow-card transition-all hover:-translate-y-0.5 hover:border-lavender/60 hover:shadow-pop"
          >
            <div
              aria-hidden
              className="pointer-events-none absolute inset-0 opacity-35"
              style={{
                background:
                  'radial-gradient(70% 120% at 10% 0%, rgba(128,108,245,0.3), transparent 65%)',
              }}
            />
            <div className="relative flex items-center justify-between gap-2 border-b border-white/15 pb-2">
              <span className="font-display text-micro tracking-[0.3em] text-text3 uppercase">
                The Vault Gazette
              </span>
              <Badge tone="lavender">Preview</Badge>
            </div>
            <div className="relative mt-3 flex items-center gap-2 text-micro text-text3">
              <span className="num">Issue #{current.issue_number}</span>
              <span>·</span>
              <span className="num">
                {formatWorldTime(current.week_start_ms)} — {formatWorldTime(current.week_end_ms)}
              </span>
            </div>
            <h3 className="relative mt-2 font-display text-lg leading-snug font-bold text-text">
              {current.cover_headline}
            </h3>
            <p className="relative mt-1.5 line-clamp-2 text-micro leading-relaxed text-text2">
              {current.cover_lead}
            </p>
            <span className="relative mt-auto flex items-center gap-1.5 pt-3 text-micro font-semibold text-lavender">
              <Sparkles className="size-3.5" aria-hidden /> Read current week preview
              <ArrowRight className="size-3.5 transition-transform group-hover:translate-x-0.5" aria-hidden />
            </span>
          </button>

          {list.items.map((issue) => (
            <button
              key={issue.issue_number}
              type="button"
              onClick={() => onSelectIssue(issue.issue_number)}
              className="group flex min-h-[220px] flex-col overflow-hidden rounded-card border border-line bg-gradient-to-br from-surface via-bg to-canvas p-4 text-left shadow-card transition-all hover:-translate-y-0.5 hover:border-line-strong hover:shadow-pop"
            >
              <div className="flex items-center justify-between gap-2 border-b border-white/12 pb-2">
                <span className="font-display text-micro tracking-[0.3em] text-text3 uppercase">
                  The Vault Gazette
                </span>
                <Badge tone="neutral" mono>
                  #{issue.issue_number}
                </Badge>
              </div>
              <div className="mt-3 flex items-center gap-2 text-micro text-text3">
                <CalendarClock className="size-3" aria-hidden />
                <span className="num">
                  {formatWorldTime(issue.week_start_ms)} — {formatWorldTime(issue.week_end_ms)}
                </span>
              </div>
              <h3 className="mt-2 font-display text-base leading-snug font-bold text-text group-hover:text-lavender">
                {issue.cover_headline}
              </h3>
              <p className="mt-1.5 line-clamp-2 text-micro leading-relaxed text-text2">
                {issue.cover_lead}
              </p>
              {issue.featured_items.length > 0 && (
                <div className="mt-2.5 flex items-center gap-1.5">
                  {issue.featured_items.slice(0, 4).map((sku) => {
                    const detail = lookup.get(sku)
                    const displayName = itemDisplayName({ name: detail?.name, sku })
                    return (
                      <span
                        key={sku}
                        className="flex size-8 items-center justify-center rounded-lg border border-line bg-bg/60"
                        title={`${displayName} · ${sku}`}
                      >
                        <ItemImage
                          image={detail?.image}
                          alt={displayName}
                          className="size-6"
                        />
                      </span>
                    )
                  })}
                </div>
              )}
              <span className="mt-auto flex items-center gap-1.5 pt-3 text-micro font-semibold text-lavender-dim">
                <Newspaper className="size-3.5" aria-hidden /> Read issue
                <ArrowRight className="size-3.5 transition-transform group-hover:translate-x-0.5" aria-hidden />
              </span>
            </button>
          ))}
        </div>

        {list.items.length === 0 && (
          <div className="border-t border-line p-4">
            <EmptyState
              icon={<BookOpen className="size-5" />}
              title="No archived issues yet"
              description="The first Vault Gazette issue publishes at the next weekly reset. You can read the live preview above right now — it builds from the current week's stories, prints, flips and league tables."
            />
          </div>
        )}
      </section>
    </div>
  )
}
