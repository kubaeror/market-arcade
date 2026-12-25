import { Link } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'
import {
  ArrowLeftRight,
  Award,
  ChevronRight,
  CircleDot,
  History,
  ShieldCheck,
  Sparkles,
  Star,
  Tag,
} from 'lucide-react'

import { itemSystemsApi, marketApi } from '../../api/endpoints'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { queryKeys } from '../../api/queryKeys'
import type { PedigreeEntry, TapeEntry } from '../../api/types'
import { cn } from '../../lib/cn'
import { shortRef } from '../../lib/actorLabels'
import { venueLabel } from '../../lib/enumLabels'
import { formatRateBps, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { certificateTierLabel } from '../../lib/vault'
import { Badge } from '../ui/Badge'
import { Skeleton, SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'

function entryIcon(kind: string) {
  switch (kind) {
    case 'unboxed':
      return Sparkles
    case 'forged':
      return Sparkles
    case 'crafted':
      return Tag
    case 'trade':
      return ArrowLeftRight
    case 'certified':
      return ShieldCheck
    case 'featured':
      return Star
    case 'activated':
      return History
    default:
      return CircleDot
  }
}

export function RecentTradesList({
  trades,
  loading,
  error,
  compact = false,
}: {
  trades: TapeEntry[] | undefined
  loading?: boolean
  error?: unknown
  compact?: boolean
}) {
  if (loading) {
    return <SkeletonRows rows={3} label="Loading pedigree…" />
  }
  if (error) {
    return <p className="text-[11px] text-text3">Recent public trades could not be loaded.</p>
  }
  if (!trades || trades.length === 0) {
    return <p className="text-[11px] text-text3">No public trades recorded for this SKU yet.</p>
  }
  return (
    <ul className="space-y-1">
      {trades.slice(0, compact ? 5 : 10).map((trade) => (
        <li
          key={trade.id}
          className="flex flex-wrap items-center gap-x-2 gap-y-0.5 rounded-lg border border-line/70 bg-bg/35 px-2 py-1.5 text-[11px]"
        >
          <Badge
            tone={
              trade.venue === 'vault_retail'
                ? 'lavender'
                : trade.venue === 'vault_buyback'
                  ? 'info'
                  : 'neutral'
            }
            className="px-1.5 py-0 text-micro"
          >
            {venueLabel(trade.venue)}
          </Badge>
          <span className="num text-text2">
            {trade.qty} × {formatUsd(trade.unit_price_cents)}
          </span>
          {trade.big_print && <Badge tone="lavender" className="px-1.5 py-0 text-micro">BIG PRINT</Badge>}
          <span className="num ml-auto text-[10px] text-text3">
            {formatWorldTime(trade.world_time_ms)}
          </span>
        </li>
      ))}
    </ul>
  )
}

/**
 * Pedigree tab body for unique instances: certificate seal, append-only
 * provenance timeline, non-eligible explanation and recent public trades.
 */
export function PedigreePanel({
  instanceId,
  sku,
}: {
  instanceId: string
  sku: string
}) {
  const pedigreeQuery = useQuery({
    queryKey: queryKeys.pedigree(instanceId),
    queryFn: () => itemSystemsApi.pedigree(instanceId),
    staleTime: 5_000,
  })
  const tradesQuery = useQuery({
    queryKey: queryKeys.market.trades(sku, { limit: 8 }),
    queryFn: () => marketApi.trades(sku, { limit: 8 }),
    staleTime: 5_000,
  })
  const view = pedigreeQuery.data
  const directory = useActorDirectory()

  if (pedigreeQuery.isLoading && !view) {
    return (
      <div className="space-y-3">
        <Skeleton className="h-20 w-full rounded-card" />
        <SkeletonRows rows={5} label="Loading pedigree timeline…" />
      </div>
    )
  }

  if (pedigreeQuery.isError || !view) {
    return (
      <ErrorState
        error={pedigreeQuery.error}
        title="Could not load Pedigree"
        onRetry={() => void pedigreeQuery.refetch()}
        compact
      />
    )
  }

  if (!view.eligible) {
    return (
      <div className="space-y-4" data-testid="pedigree-ineligible">
        <div className="rounded-card border border-line bg-bg/45 p-4">
          <div className="flex items-start gap-2.5">
            <span className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-line bg-raised text-text3">
              <ShieldCheck className="size-4" aria-hidden />
            </span>
            <div>
              <h3 className="font-display text-sm font-semibold text-text">
                Not eligible for Pedigree
              </h3>
              <p className="mt-1 text-xs leading-relaxed text-text2">
                Public Pedigree and Curator Certification apply only to rare, high-value unique
                instances (rare rarity class and FVM above the provenance threshold). Common skins,
                stickers, containers and keys keep their full public history in the Global Tape and
                your private trade journal.
              </p>
              <Link
                to={`/tape?sku=${encodeURIComponent(sku)}`}
                className="mt-2 inline-flex items-center gap-1 text-xs font-semibold text-lavender-dim hover:underline"
              >
                Open this SKU on the Global Tape <ChevronRight className="size-3" aria-hidden />
              </Link>
            </div>
          </div>
        </div>
        <div>
          <h4 className="micro-label mb-2 text-text3">Recent public trades</h4>
          <RecentTradesList
            trades={tradesQuery.data?.items}
            loading={tradesQuery.isLoading}
            error={tradesQuery.isError ? tradesQuery.error : undefined}
          />
        </div>
      </div>
    )
  }

  return (
    <div className="space-y-4" data-testid="pedigree-eligible">
      <div
        className={cn(
          'rounded-card border p-3',
          view.certificate
            ? 'border-profit/30 bg-profit/[0.04]'
            : 'border-line bg-bg/45',
        )}
      >
        <div className="flex items-start gap-3">
          <span
            className={cn(
              'flex size-9 shrink-0 items-center justify-center rounded-xl border',
              view.certificate
                ? 'border-profit/35 bg-profit/10 text-profit'
                : 'border-line bg-raised text-text3',
            )}
          >
            {view.certificate ? (
              <Award className="size-4.5" aria-hidden />
            ) : (
              <ShieldCheck className="size-4.5" aria-hidden />
            )}
          </span>
          <div className="min-w-0 flex-1">
            {view.certificate ? (
              <>
                <div className="flex flex-wrap items-center gap-2">
                  <p className="font-display text-sm font-semibold text-text">
                    {certificateTierLabel(view.certificate.tier)}
                  </p>
                  {view.featured && <Badge tone="lavender">Featured</Badge>}
                  <Badge tone="profit" title={view.certificate.id}>
                    Seal {shortRef(view.certificate.id)}
                  </Badge>
                </div>
                <p className="mt-1 text-[11px] text-text2">
                  Curator score{' '}
                  <span className="num text-text">{view.certificate.score}</span> · valuation premium{' '}
                  <span className="num text-profit">
                    +{formatRateBps(view.certificate.premium_bps)}
                  </span>{' '}
                  · certified {formatWorldTime(view.certificate.certified_at_ms)}
                </p>
              </>
            ) : (
              <>
                <p className="font-display text-sm font-semibold text-text">
                  No curator certificate yet
                </p>
                <p className="mt-1 text-[11px] leading-relaxed text-text2">
                  Available through Curator Certification once Iris Chen reaches Trust 3 (Collector
                  Circle). Certification is one-time and adds a bounded collector premium.
                </p>
              </>
            )}
            <p className="num mt-1.5 text-[10px] text-text3">
              Provenance active {view.activated_at_ms ? formatWorldTime(view.activated_at_ms) : '—'} ·
              total premium cap applied{' '}
              {formatRateBps(view.premium_bps)} · {view.entries.length} timeline entr
              {view.entries.length === 1 ? 'y' : 'ies'}
            </p>
          </div>
        </div>
      </div>

      <div>
        <h4 className="micro-label mb-2 flex items-center gap-1.5 text-text3">
          <History className="size-3.5" aria-hidden /> Provenance timeline
        </h4>
        {view.entries.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-3 py-4 text-[11px] text-text3">
            No pedigree entries recorded yet. The activation marker and future venue moves will appear
            here.
          </p>
        ) : (
          <ol className="relative space-y-2 border-l border-line pl-4">
            {[...view.entries]
              .sort((a, b) => a.seq - b.seq)
              .map((entry: PedigreeEntry) => {
                const Icon = entryIcon(entry.kind)
                return (
                  <li key={entry.seq} className="relative">
                    <span className="absolute top-1 -left-[25px] flex size-4 items-center justify-center rounded-full border border-line bg-surface text-text3">
                      <Icon className="size-2.5" aria-hidden />
                    </span>
                    <div className="rounded-lg border border-line/80 bg-bg/40 px-2.5 py-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge tone={entry.kind === 'certified' ? 'profit' : entry.kind === 'unboxed' || entry.kind === 'forged' ? 'lavender' : 'neutral'} className="px-1.5 py-0 text-micro">
                          {humanizeKey(entry.kind)}
                        </Badge>
                        {entry.big_pull && <Badge tone="lavender" className="px-1.5 py-0 text-micro">BIG PULL</Badge>}
                        {entry.venue && (
                          <Badge tone="info" className="px-1.5 py-0 text-micro">
                            {venueLabel(entry.venue)}
                          </Badge>
                        )}
                        {entry.price_cents != null && (
                          <span className="num text-[10px] text-lavender">
                            {formatUsd(entry.price_cents)}
                          </span>
                        )}
                        <span className="num ml-auto text-[10px] text-text3">
                          {formatWorldTime(entry.at_ms)}
                        </span>
                      </div>
                      <p className="mt-1 text-[11px] leading-snug text-text2">{entry.note}</p>
                      {(entry.buyer_id || entry.seller_id) && (
                        <p className="num mt-0.5 text-[10px] text-text3">
                          {entry.seller_id ? (
                            <span title={entry.seller_id}>
                              Seller {directory.label(entry.seller_id, 'Trader')}
                            </span>
                          ) : null}
                          {entry.seller_id && entry.buyer_id ? ' → ' : ''}
                          {entry.buyer_id ? (
                            <span title={entry.buyer_id}>
                              Buyer {directory.label(entry.buyer_id, 'Trader')}
                            </span>
                          ) : null}
                        </p>
                      )}
                    </div>
                  </li>
                )
              })}
          </ol>
        )}
      </div>

      <div>
        <h4 className="micro-label mb-2 text-text3">Recent public trades</h4>
        <RecentTradesList
          trades={tradesQuery.data?.items}
          loading={tradesQuery.isLoading}
          error={tradesQuery.isError ? tradesQuery.error : undefined}
        />
      </div>
    </div>
  )
}
