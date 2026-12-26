import { Clock3, Flame, Layers, ShoppingBag } from 'lucide-react'

import type { LotView, MarketItemSummary } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { lotTitle, shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { formatDiscountBps, formatDuration, formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { lotDiscountBps, lotFvmTotalCents, lotStatusLabel, lotStatusTone, lotSellerLabel } from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { Countdown } from '../ui/Countdown'
import { LotContents } from './LotParts'

export function BundleLotCard({
  lot,
  profileId,
  lookup,
  nowMs,
  onOpen,
  onBuy,
}: {
  lot: LotView
  profileId: string
  lookup: Map<string, MarketItemSummary>
  nowMs: number
  onOpen: () => void
  onBuy: () => void
}) {
  const directory = useActorDirectory(profileId)
  const price = lot.price_cents ?? lot.current_price_cents
  const fvmTotal = lotFvmTotalCents(lot.items)
  const discountBps = lotDiscountBps(price, fvmTotal)
  const own = lot.owner_profile_id === profileId
  const live = lot.status === 'live' && lot.end_at_ms > nowMs
  const ageMs = Math.max(0, nowMs - lot.created_at_ms)
  const discountLabel =
    discountBps == null
      ? '—'
      : discountBps >= 0
        ? formatDiscountBps(discountBps)
        : `+${formatPercentBps(Math.abs(discountBps), { signed: false, decimals: 0 })}`

  return (
    <Card className="flex flex-col gap-3" data-testid="bundle-lot-card">
      <header className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <h3 className="truncate font-display text-sm font-semibold text-text">
              {lotTitle(lot, { lookup })}
            </h3>
            <Badge tone={lotStatusTone(lot.status)}>{lotStatusLabel(lot.status)}</Badge>
            {own && <Badge tone="lavender">Your lot</Badge>}
          </div>
          <p className="mt-0.5 text-micro text-text3">
            <span className="num" title={lot.id}>
              {shortRef(lot.id)}
            </span>{' '}
            · Seller {lotSellerLabel(lot, profileId, { names: directory.names })} · listed {formatDuration(ageMs)} ago
          </p>
        </div>
        <div className="shrink-0 text-right">
          <p className="num font-display text-base font-bold text-lavender">{formatUsd(price)}</p>
          <p className="text-micro tracking-wide text-text3 uppercase">Whole lot price</p>
        </div>
      </header>

      <LotContents items={lot.items} lookup={lookup} collapsedCount={4} />

      <div className="grid grid-cols-3 gap-2 text-center">
        <div className="rounded-inner border border-line bg-bg/50 px-2 py-1.5">
          <p className="text-micro tracking-wide text-text3 uppercase">FVM total</p>
          <p className="num mt-0.5 text-xs font-semibold text-text">{formatUsd(fvmTotal)}</p>
        </div>
        <div className="rounded-inner border border-line bg-bg/50 px-2 py-1.5">
          <p className="text-micro tracking-wide text-text3 uppercase">Discount vs FVM</p>
          <p
            className={cn(
              'num mt-0.5 inline-flex items-center gap-1 text-xs font-semibold',
              discountBps != null && discountBps > 0 ? 'text-profit' : 'text-text2',
            )}
          >
            {discountBps != null && discountBps > 0 && <Flame className="size-3" aria-hidden />}
            {discountLabel}
          </p>
        </div>
        <div className="rounded-inner border border-line bg-bg/50 px-2 py-1.5">
          <p className="text-micro tracking-wide text-text3 uppercase">Contents</p>
          <p className="num mt-0.5 inline-flex items-center gap-1 text-xs font-semibold text-text">
            <Layers className="size-3 text-text3" aria-hidden />
            {lot.item_count} pos · {formatQty(lot.unit_count)}u
          </p>
        </div>
      </div>

      <footer className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
        <span className="inline-flex items-center gap-1 text-body-lg text-text3">
          <Clock3 className="size-3.5" aria-hidden />
          {live ? (
            <>
              Ends in <Countdown targetMs={lot.end_at_ms} nowMs={nowMs} className="text-text2" />
            </>
          ) : lot.status === 'live' ? (
            'Ended'
          ) : (
            lotStatusLabel(lot.status)
          )}
        </span>
        <div className="flex items-center gap-2">
          <Button variant="secondary" size="sm" onClick={onOpen}>
            Details
          </Button>
          {live && !own && (
            <Button
              variant="primary"
              size="sm"
              leftIcon={<ShoppingBag className="size-3.5" />}
              onClick={onBuy}
            >
              Buy lot
            </Button>
          )}
        </div>
      </footer>
    </Card>
  )
}
