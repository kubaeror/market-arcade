import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  Bell,
  BellRing,
  ExternalLink,
  ShieldCheck,
  ShoppingCart,
  Timer,
} from 'lucide-react'

import type { PromoView, VaultItemDetail } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatDiscountBps,
  formatPercentBps,
  formatQty,
  formatRateBps,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { intakeMeta } from '../../lib/vault'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { RarityBar } from '../ui/RarityBar'
import { WatchlistButton } from '../market/WatchlistButton'
import { IntakeStateBadge, StockCapsMeter } from './IntakeParts'

export function VaultDetailHero({
  detail,
  promo,
  promoProgress,
  discount,
  variantLine,
  worldTimeMs,
  watched,
  watchPending,
  onToggleWatch,
  orderable,
  effectiveQty,
  onQtyChange,
  onAddStackToCart,
  onBuyStackNow,
  ownedUnits,
  sellDisabledReason,
  onOpenSell,
  blocked,
  onNotifyWatch,
}: {
  detail: VaultItemDetail
  promo: PromoView | null
  promoProgress: number
  discount: number
  variantLine: string
  worldTimeMs: number
  watched: boolean
  watchPending: boolean
  onToggleWatch: (sku: string, next: boolean) => void
  orderable: number
  effectiveQty: number
  onQtyChange: (qty: number) => void
  onAddStackToCart: () => void
  onBuyStackNow: () => void
  ownedUnits: number
  sellDisabledReason: string | null
  onOpenSell: () => void
  blocked: boolean
  onNotifyWatch: () => void
}) {
  const soldOut = orderable <= 0
  const limited = !blocked && (detail.intake_state !== 'open' || detail.category_state !== 'open')
  return (
      <section
        className="panel-surface relative overflow-hidden"
        style={{
          background: `radial-gradient(80% 120% at 8% 0%, ${detail.rarity_color}1f 0%, transparent 55%), #221f2c`,
        }}
      >
        <div className="bg-grid pointer-events-none absolute inset-0 opacity-25" aria-hidden />
        <div className="relative grid gap-5 p-4 md:grid-cols-[minmax(220px,300px)_minmax(0,1fr)] md:p-6">
          <div
            className="relative flex aspect-square items-center justify-center overflow-hidden rounded-panel border border-line"
            style={{
              background: `radial-gradient(90% 90% at 50% 35%, ${detail.rarity_color}26 0%, #100f14 72%)`,
            }}
          >
            <ItemImage
              image={detail.image}
              alt={detail.name}
              className="size-full p-6"
              glowColor={detail.rarity_color}
              eager
            />
            {promo && (
              <span className="num absolute top-3 left-3 rounded-md border border-gold/45 bg-black/70 px-2 py-1 text-xs font-bold text-gold backdrop-blur">
                PROMO {formatDiscountBps(promo.discount_bps)}
              </span>
            )}
            {!promo && discount > 0 && (
              <span className="num absolute top-3 left-3 rounded-md border border-profit/40 bg-black/65 px-2 py-1 text-xs font-bold text-profit backdrop-blur">
                {formatDiscountBps(discount)} vs Steam
              </span>
            )}
            <div className="absolute inset-x-3 bottom-3 flex items-end justify-between gap-2">
              <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
              {detail.provenance_eligible && (
                <Badge tone="cyan">
                  <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
                </Badge>
              )}
            </div>
            <RarityBar color={detail.rarity_color} className="absolute inset-x-0 bottom-0" />
          </div>

          <div className="flex min-w-0 flex-col">
            <div className="flex flex-wrap items-center gap-2">
              <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
              <Badge tone="neutral">{detail.category_name}</Badge>
              <IntakeStateBadge state={detail.intake_state} scope="SKU" />
              <IntakeStateBadge state={detail.category_state} scope="Category" />
              <Badge
                tone={
                  detail.demand_label === 'heating'
                    ? 'profit'
                    : detail.demand_label === 'cooling'
                      ? 'loss'
                      : 'info'
                }
              >
                Demand {humanizeKey(detail.demand_label)}
              </Badge>
              {detail.quote.buyback_suspended && <Badge tone="loss">Buyback suspended</Badge>}
            </div>

            <div className="mt-2 flex items-start justify-between gap-3">
              <div className="min-w-0">
                <h1 className="font-display text-2xl leading-tight font-bold tracking-tight text-text md:text-3xl">
                  {detail.name}
                </h1>
                {variantLine && <p className="mt-1 text-sm text-text2">{variantLine}</p>}
              </div>
              <WatchlistButton
                sku={detail.sku}
                watched={watched}
                pending={watchPending}
                onToggle={onToggleWatch}
                withLabel
                size="md"
              />
            </div>

            <div className="mt-3 flex flex-wrap items-end gap-x-5 gap-y-2">
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Vault price</p>
                <p className={cn('num text-2xl font-bold', soldOut ? 'text-text3' : 'text-gold')}>
                  {soldOut ? 'Sold out' : formatUsd(detail.sale_cents)}
                </p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Steam reference</p>
                <p className="num text-sm text-text2 line-through decoration-text3/60">
                  {formatUsd(detail.reference_price_cents)}
                </p>
              </div>
              {discount > 0 && (
                <div>
                  <p className="text-[10px] tracking-wide text-text3 uppercase">Discount</p>
                  <p className="num text-sm font-semibold text-profit">
                    {formatPercentBps(discount, { signed: false, decimals: 1 })} below Steam
                  </p>
                </div>
              )}
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Buyback quote</p>
                {detail.buyback_available && detail.buyback_cents != null ? (
                  <p className="num text-sm font-semibold text-gold">
                    {formatUsd(detail.buyback_cents)}
                  </p>
                ) : (
                  <p className="text-sm font-semibold text-loss">Not buying</p>
                )}
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">FVM</p>
                <p className="num text-sm text-cyan">{formatUsd(detail.fvm_cents)}</p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Retail stock</p>
                <p className="num text-sm text-text">
                  {formatQty(detail.stock_units)} unit{detail.stock_units === 1 ? '' : 's'}
                </p>
              </div>
            </div>

            {detail.description && (
              <p className="mt-3 max-w-3xl text-xs leading-relaxed text-text2">{detail.description}</p>
            )}

            {promo && (
              <div className="mt-3 max-w-xl rounded-card border border-gold/25 bg-gold/[0.05] px-3 py-2">
                <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                  <span className="inline-flex items-center gap-1.5 font-semibold text-gold">
                    <Timer className="size-3.5" aria-hidden /> Flash deal · limit{' '}
                    {formatQty(promo.qty_sold)} / {formatQty(promo.qty_limit)} sold
                  </span>
                  <Countdown
                    targetMs={promo.end_at_ms}
                    nowMs={worldTimeMs}
                    prefix="Ends in"
                    className="text-gold"
                  />
                </div>
                <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-white/10">
                  <div
                    className="h-full rounded-full bg-gradient-to-r from-[#d6d9ff] to-gold"
                    style={{ width: `${Math.max(0, promoProgress)}%` }}
                  />
                </div>
                <p className="num mt-1 text-[10px] text-text3">
                  {formatQty(promo.remaining_qty)} of {formatQty(promo.qty_limit)} promo units left ·
                  promo purchases keep a capped Vault buyback guard
                </p>
              </div>
            )}

            <div className="mt-4 grid gap-3 sm:grid-cols-2">
              <StockCapsMeter
                stock={detail.stock_units}
                softCap={detail.soft_cap_units}
                hardCap={detail.hard_cap_units}
              />
              <div className="space-y-1">
                <div className="flex items-center justify-between text-[10px] text-text3">
                  <span>Stock health vs target</span>
                  <span className="num">
                    {formatRateBps(detail.stock_health_bps, 0)} ·{' '}
                    {detail.days_of_supply >= 9999 ? 'no recent sales' : `${detail.days_of_supply}d supply`}
                  </span>
                </div>
                <div className="h-2 overflow-hidden rounded-full bg-white/8">
                  <div
                    className="h-full rounded-full bg-gradient-to-r from-gold to-gold-dim"
                    style={{ width: `${Math.min(100, Math.max(0, detail.stock_health_bps / 100))}%` }}
                  />
                </div>
              </div>
            </div>

            {detail.stackable ? (
              <div className="mt-4 space-y-2 rounded-card border border-line bg-bg/40 p-3">
                <div className="flex flex-wrap items-end justify-between gap-3">
                  <div>
                    <span className="mb-1 block text-[11px] font-medium text-text2">
                      Quantity{' '}
                      <span className="font-normal text-text3">
                        (max {formatQty(orderable)} — bounded by stock / promo cap)
                      </span>
                    </span>
                    <QuantityStepper
                      value={effectiveQty}
                      min={1}
                      max={Math.max(1, orderable)}
                      onChange={onQtyChange}
                      label={`${detail.name} quantity`}
                      disabled={soldOut}
                      showSlider={orderable > 5 && orderable <= 500}
                      presets={[1, 5, 10].filter(
                        (preset) => preset < orderable && preset !== effectiveQty,
                      )}
                    />
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      variant="secondary"
                      size="md"
                      disabled={soldOut}
                      onClick={onAddStackToCart}
                      leftIcon={<ShoppingCart className="size-4" />}
                    >
                      Add to cart
                    </Button>
                    <Button variant="primary" size="md" disabled={soldOut} onClick={onBuyStackNow}>
                      {soldOut ? 'Sold out' : `Buy now · ${formatUsd(detail.sale_cents * effectiveQty)}`}
                    </Button>
                  </div>
                </div>
              </div>
            ) : (
              <div className="mt-4 flex flex-wrap items-center gap-2 rounded-card border border-line bg-bg/40 p-3 text-xs text-text2">
                <span>
                  <span className="num font-semibold text-text">
                    {detail.instances.length}
                  </span>{' '}
                  unique instance{detail.instances.length === 1 ? '' : 's'} in retail stock —
                  choose float, pattern and stickers in the list below.
                </span>
              </div>
            )}

            {ownedUnits > 0 && (
              <div className="mt-3 space-y-2 border-t border-line pt-3">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-[11px] text-text3">
                    You own <span className="num font-semibold text-text">{formatQty(ownedUnits)}</span>{' '}
                    unit{ownedUnits === 1 ? '' : 's'} of this SKU
                  </span>
                  {sellDisabledReason ? (
                    <span title={sellDisabledReason}>
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled
                        leftIcon={<ExternalLink className="size-3.5" />}
                      >
                        Sell yours
                      </Button>
                    </span>
                  ) : (
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={onOpenSell}
                      leftIcon={<ExternalLink className="size-3.5" />}
                    >
                      Sell yours
                    </Button>
                  )}
                  {sellDisabledReason && (
                    <span className="text-[11px] text-warn">{sellDisabledReason}</span>
                  )}
                </div>
                {blocked && (
                  <div className="flex flex-wrap items-center gap-2 rounded-card border border-loss/25 bg-loss/[0.04] p-2.5 text-[11px] text-text2">
                    <AlertTriangle className="size-3.5 shrink-0 text-loss" aria-hidden />
                    <span>Intake FULL — sell elsewhere or get notified when Vault buys again:</span>
                    <Link
                      to={`/market/${encodeURIComponent(detail.sku)}?intent=sell`}
                      className="inline-flex items-center gap-1 font-semibold text-cyan hover:underline"
                    >
                      Sell on Market
                    </Link>
                    <Link
                      to="/exchange?tab=lot-house"
                      className="inline-flex items-center gap-1 font-semibold text-gold hover:underline"
                    >
                      Create bundle lot
                    </Link>
                    <button
                      type="button"
                      onClick={onNotifyWatch}
                      disabled={watchPending || watched}
                      className="inline-flex items-center gap-1 font-semibold text-gold hover:underline disabled:text-text3 disabled:no-underline"
                    >
                      {watched ? (
                        <>
                          <BellRing className="size-3" aria-hidden /> Watching intake
                        </>
                      ) : (
                        <>
                          <Bell className="size-3" aria-hidden /> Notify me when Vault buys again
                        </>
                      )}
                    </button>
                  </div>
                )}
              </div>
            )}

            {limited && (
              <p className="mt-2 flex items-start gap-1.5 text-[11px] text-warn">
                <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                Intake is {intakeMeta(detail.intake_state).shortLabel} — buyback quotes are reduced and
                quota may be tighter than normal.
              </p>
            )}
          </div>
        </div>

        {detail.variants.length > 1 && (
          <div className="relative border-t border-line bg-bg/30 px-4 py-3 md:px-6">
            <div className="mb-1.5 flex items-center justify-between">
              <span className="micro-label text-text3">
                Variants · {detail.variants.length} sibling SKUs
              </span>
              <span className="text-[10px] text-text3">Switch wear/edition without losing your place</span>
            </div>
            <div className="flex gap-1.5 overflow-x-auto pb-1 scrollbar-none">
              {detail.variants.map((variant) => {
                const active = variant.sku === detail.sku
                const label = [
                  variant.wear,
                  variant.edition && variant.edition !== 'normal' ? variant.edition : null,
                ]
                  .filter(Boolean)
                  .join(' · ')
                return (
                  <Link
                    key={variant.sku}
                    to={`/vault/${encodeURIComponent(variant.sku)}`}
                    aria-current={active ? 'page' : undefined}
                    className={cn(
                      'flex shrink-0 items-center gap-2 rounded-control border px-2.5 py-1.5 text-[11px] transition-colors',
                      active
                        ? 'border-gold/45 bg-gold/10 text-gold'
                        : 'border-line bg-surface/60 text-text2 hover:border-line-strong hover:text-text',
                    )}
                    title={variant.name}
                  >
                    <span className="font-medium capitalize">{label || 'Variant'}</span>
                    <span className="num text-text">{formatUsd(variant.sale_cents)}</span>
                    <span className="num text-[9px] text-text3">{variant.stock_units} left</span>
                  </Link>
                )
              })}
            </div>
          </div>
        )}
      </section>
  )
}
