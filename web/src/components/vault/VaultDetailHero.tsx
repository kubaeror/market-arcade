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
  formatFloatMicro,
  formatPercentBps,
  formatQty,
  formatRateBps,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { editionLabel } from '../../lib/catalogFacets'
import { wearText } from '../../lib/enumLabels'
import { floatView } from '../../lib/floatView'
import { intakeMeta } from '../../lib/vault'
import {
  effectivePromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemTradable,
} from '../../lib/tradability'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { FloatBadges } from '../ui/FloatBadges'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { RarityBar } from '../ui/RarityBar'
import { PriceFlash } from '../ui/PriceFlash'
import { WatchlistButton } from '../market/WatchlistButton'
import { IntakeStateBadge, StockCapsMeter } from './IntakeParts'
import { isBulkPurchasable, vaultOfferPricing } from './vaultCardHelpers'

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
  const displayName = itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })
  const tradable = isItemTradable(detail)
  const activePromo = tradable ? promo : null
  const effectivePromoUnits = activePromo
    ? effectivePromoAvailableUnits({
        promo: activePromo,
        promo_available_units: detail.promo_available_units,
        stock_units: detail.stock_units,
        tradable: detail.tradable,
      })
    : null
  const promoText = promoAvailabilityText(effectivePromoUnits, activePromo?.qty_limit)
  const promoLabel = promoAvailabilityLabel(promoText, detail.sale_cents)
  const promoHasUnits = effectivePromoUnits != null && effectivePromoUnits > 0
  const limited = tradable && !blocked && (detail.intake_state !== 'open' || detail.category_state !== 'open')
  const bulkPurchasable = isBulkPurchasable(detail)
  const offerPricing = vaultOfferPricing(detail)
  const floats = floatView({
    floatless: detail.floatless,
    preview_float_micro: detail.preview_float_micro,
    preview_float_percentile_bps: detail.preview_float_percentile_bps,
    preview_float_tier: detail.preview_float_tier,
    preview_float_badges: detail.preview_float_badges,
  })
  return (
    <section
      className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card"
      style={{
        background: `radial-gradient(70% 110% at 8% 0%, ${detail.rarity_color}1c 0%, transparent 55%), var(--color-surface)`,
      }}
    >
      <div className="relative grid gap-4 p-4 md:grid-cols-[minmax(220px,300px)_minmax(0,1fr)] md:p-5">
        <div
          className="relative flex aspect-square items-center justify-center overflow-hidden rounded-card border border-line"
          style={{
            background: `radial-gradient(90% 90% at 50% 35%, ${detail.rarity_color}26 0%, var(--color-canvas) 72%)`,
          }}
        >
          <ItemImage
            image={detail.image}
            alt={displayName}
            className="size-full p-6"
            glowColor={detail.rarity_color}
            eager
          />
          {activePromo && promoHasUnits && (
            <span className="num absolute top-3 left-3 inline-flex items-center gap-1 rounded-md bg-lavender px-2 py-1 text-xs font-extrabold text-on-accent shadow-sm">
              PROMO {formatDiscountBps(activePromo.discount_bps)}
            </span>
          )}
          {!activePromo && discount > 0 && (
            <span className="num absolute top-3 left-3 rounded-md bg-mint px-2 py-1 text-xs font-extrabold text-on-mint shadow-sm">
              {formatDiscountBps(discount)} vs Steam
            </span>
          )}
          <div className="absolute inset-x-3 bottom-3 flex items-end justify-between gap-2">
            <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
            {detail.provenance_eligible && (
              <Badge tone="lavender">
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
            {detail.collection_name && <Badge tone="outline">{detail.collection_name}</Badge>}
            {tradable && (
              <>
                <IntakeStateBadge state={detail.intake_state} scope="SKU" />
                <IntakeStateBadge state={detail.category_state} scope="Category" />
              </>
            )}
            {!tradable && (
              <Badge tone="neutral" title={NON_TRADABLE_REASON}>
                {NOT_TRADABLE_LABEL}
              </Badge>
            )}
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
            {tradable && detail.quote.buyback_suspended && <Badge tone="loss">Buyback suspended</Badge>}
          </div>

          <div className="mt-2 flex items-start justify-between gap-3">
            <div className="min-w-0">
              <h1
                className="text-[22px] leading-tight font-bold tracking-tight text-white md:text-[28px]"
                title={displayName}
              >
                {displayName}
              </h1>
              {variantLine && <p className="mt-1 text-xs text-text2">{variantLine}</p>}
              <div className="mt-2 flex flex-wrap items-center gap-1.5 text-micro text-text3">
                {(detail.preview_wear ?? detail.wear) && (
                  <span className="rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                    Wear <span className="text-text2">{wearText(detail.preview_wear ?? detail.wear) ?? '—'}</span>
                  </span>
                )}
                {floats.float_micro != null && (
                  <span className="num rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                    Float <span className="text-text2">{formatFloatMicro(floats.float_micro)}</span>
                  </span>
                )}
                <FloatBadges
                  badges={floats.float_badges}
                  tier={floats.float_tier}
                  testId="vault-detail-float-badges"
                />
                {(detail.preview_edition ?? detail.edition) && (
                  <span className="rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                    Edition{' '}
                    <span className="text-text2">
                      {editionLabel(detail.preview_edition ?? detail.edition) ??
                        (detail.preview_edition ?? detail.edition)}
                    </span>
                  </span>
                )}
                {(detail.preview_stickers?.length ?? 0) > 0 && (
                  <span className="inline-flex items-center gap-1 rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                    {(detail.preview_stickers ?? []).slice(0, 5).map((sticker) => (
                      <span
                        key={`${sticker.slot}:${sticker.sticker_sku}`}
                        title={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                      >
                        {sticker.image ? (
                          <img
                            src={`/images/${encodeURIComponent(sticker.image)}`}
                            alt=""
                            loading="lazy"
                            className="size-4 object-contain"
                          />
                        ) : (
                          <span className="text-micro">S</span>
                        )}
                      </span>
                    ))}
                  </span>
                )}
              </div>
            </div>
            <WatchlistButton
              sku={detail.sku}
              displayName={displayName}
              watched={watched}
              pending={watchPending}
              onToggle={onToggleWatch}
              withLabel
              size="md"
            />
          </div>

          <div className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6">
            <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Vault price</p>
              <p className={cn('num mt-0.5 text-lg font-bold', soldOut ? 'text-text3' : 'text-white')}>
                {soldOut ? (
                  'Sold out'
                ) : offerPricing ? (
                  offerPricing.rangeLabel
                ) : (
                  <PriceFlash valueCents={detail.sale_cents}>
                    {formatUsd(detail.sale_cents)}
                  </PriceFlash>
                )}
              </p>
              {offerPricing && (
                <p className="num mt-0.5 text-micro text-text3" data-testid="vault-detail-offer-summary">
                  {offerPricing.offerCount} offers
                  {offerPricing.depthUnits != null
                    ? ` · ${formatQty(offerPricing.depthUnits)} units depth`
                    : ''}
                </p>
              )}
            </div>
            <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Steam reference</p>
              <p className="num mt-0.5 text-sm text-text2 line-through decoration-text3/60">
                {formatUsd(detail.reference_price_cents)}
              </p>
            </div>
            {discount > 0 && (
              <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Discount</p>
                <p className="num mt-0.5 text-sm font-semibold text-mint">
                  {formatPercentBps(discount, { signed: false, decimals: 1 })} below Steam
                </p>
              </div>
            )}
            <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Buyback quote</p>
              {!tradable ? (
                <p
                  className="mt-0.5 text-sm font-semibold text-text2"
                  title={NON_TRADABLE_REASON}
                >
                  Not tradable
                </p>
              ) : detail.buyback_available && detail.buyback_cents != null ? (
                <p className="num mt-0.5 text-sm font-semibold text-mint">
                  {formatUsd(detail.buyback_cents)}
                </p>
              ) : (
                <p className="mt-0.5 text-sm font-semibold text-loss">Not buying</p>
              )}
              {(detail.buyback_depth_units ?? 0) > 0 && (
                <p
                  className="num mt-0.5 text-micro text-text3"
                  data-testid="vault-buyback-depth"
                >
                  {formatQty(detail.buyback_depth_units ?? 0)} units ·{' '}
                  {detail.bid_levels?.length ?? 0} bid levels
                </p>
              )}
            </div>
            <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">FVM</p>
              <p className="num mt-0.5 text-sm text-lavender-dim">{formatUsd(detail.fvm_cents)}</p>
            </div>
            <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Retail stock</p>
              <p className="num mt-0.5 text-sm text-text">
                {formatQty(detail.stock_units)} unit{detail.stock_units === 1 ? '' : 's'}
              </p>
            </div>
          </div>

          {detail.description && (
            <p className="mt-3 max-w-3xl text-xs leading-relaxed text-text2">{detail.description}</p>
          )}

          {activePromo && (
            <div className="mt-3 max-w-xl rounded-card border border-purple/35 bg-purple/10 px-3 py-2">
              <div className="flex flex-wrap items-center justify-between gap-2 text-micro">
                <span className="inline-flex items-center gap-1.5 font-semibold text-lavender">
                  <Timer className="size-3.5" aria-hidden /> Flash deal · allocation{' '}
                  {formatQty(activePromo.qty_sold)} / {formatQty(activePromo.qty_limit)} sold
                </span>
                <Countdown
                  targetMs={activePromo.end_at_ms}
                  nowMs={worldTimeMs}
                  prefix="Ends in"
                  className="text-lavender-dim"
                />
              </div>
              <div
                className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-white/10"
                role="progressbar"
                aria-label="Promo allocation progress (raw counters)"
                aria-valuemin={0}
                aria-valuemax={Math.max(0, activePromo.qty_limit)}
                aria-valuenow={Math.max(0, Math.min(activePromo.qty_limit, activePromo.qty_sold))}
                title={`Promo allocation progress: ${formatQty(activePromo.qty_sold)} of ${formatQty(activePromo.qty_limit)} sold (${
                  effectivePromoUnits != null ? `${formatQty(effectivePromoUnits)} currently purchasable` : 'no effective units'
                })`}
              >
                <div
                  className="h-full rounded-full bg-gradient-to-r from-purple to-lavender"
                  style={{ width: `${Math.max(0, promoProgress)}%` }}
                />
              </div>
              <p className={cn('num mt-1 text-micro', promoHasUnits ? 'text-text3' : 'text-warn')}>
                <span title={promoLabel ?? undefined} aria-label={promoLabel ?? undefined}>
                  {promoText}
                </span>
                {promoHasUnits ? ' · promo purchases keep a capped Vault buyback guard' : ''}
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
              <div className="flex items-center justify-between text-micro text-text3">
                <span>Stock health vs target</span>
                <span className="num">
                  {formatRateBps(detail.stock_health_bps, 0)} ·{' '}
                  {detail.days_of_supply >= 9999 ? 'no recent sales' : `${detail.days_of_supply}d supply`}
                </span>
              </div>
              <div className="h-2 overflow-hidden rounded-full bg-white/8">
                <div
                  className="h-full rounded-full bg-gradient-to-r from-purple to-lavender"
                  style={{ width: `${Math.min(100, Math.max(0, detail.stock_health_bps / 100))}%` }}
                />
              </div>
            </div>
          </div>

          {bulkPurchasable ? (
            <div className="mt-4 space-y-2 rounded-card border border-line bg-bg/40 p-3">
              <div className="flex flex-wrap items-end justify-between gap-3">
                <div>
                  <span className="mb-1 block text-micro font-medium text-text2">
                    Quantity{' '}
                    <span className="font-normal text-text3">
                      (max {formatQty(orderable)} —{' '}
                      {tradable ? 'bounded by stock / promo cap' : 'bounded by stock'})
                    </span>
                  </span>
                  <QuantityStepper
                    value={effectiveQty}
                    min={1}
                    max={Math.max(1, orderable)}
                    onChange={onQtyChange}
                    label={`${displayName} quantity`}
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
                  {tradable ? (
                    <Link
                      to={`/trade?search=${encodeURIComponent(detail.base_name)}`}
                      className="inline-flex h-10 items-center rounded-control border border-line bg-raised px-3 text-xs font-semibold text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
                    >
                      Trade
                    </Link>
                  ) : (
                    <span title={NON_TRADABLE_REASON}>
                      <Button variant="secondary" size="md" disabled>
                        Trade unavailable
                      </Button>
                    </span>
                  )}
                </div>
              </div>
            </div>
          ) : (
            <div className="mt-4 flex flex-wrap items-center gap-2 rounded-card border border-line bg-bg/40 p-3 text-xs text-text2">
              <span className="min-w-0 flex-1">
                <span className="num font-semibold text-text">
                  {detail.instances.length}
                </span>{' '}
                unique instance{detail.instances.length === 1 ? '' : 's'} in retail stock —
                choose float, pattern and stickers in the list below.
              </span>
              {tradable ? (
                <Link
                  to={`/trade?search=${encodeURIComponent(detail.base_name)}`}
                  className="inline-flex h-9 shrink-0 items-center rounded-control border border-line bg-raised px-3 text-xs font-semibold text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
                >
                  Trade
                </Link>
              ) : (
                <span title={NON_TRADABLE_REASON}>
                  <Button variant="secondary" size="sm" disabled>
                    Trade unavailable
                  </Button>
                </span>
              )}
            </div>
          )}
          {!tradable && (
            <p role="note" className="mt-2 flex items-start gap-1.5 text-micro text-text2">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
              {NON_TRADABLE_REASON} Vault retail purchase remains available at normal price.
            </p>
          )}

          {ownedUnits > 0 && (
            <div className="mt-3 space-y-2 border-t border-line pt-3">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-micro text-text3">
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
                  <span className="text-micro text-warn">{sellDisabledReason}</span>
                )}
              </div>
              {blocked && tradable && (
                <div className="flex flex-wrap items-center gap-2 rounded-card border border-loss/25 bg-loss/[0.04] p-2.5 text-micro text-text2">
                  <AlertTriangle className="size-3.5 shrink-0 text-loss" aria-hidden />
                  <span>Intake FULL — sell elsewhere or get notified when Vault buys again:</span>
                  <Link
                    to={`/market/${encodeURIComponent(detail.sku)}?intent=sell`}
                    className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline"
                  >
                    Sell on Market
                  </Link>
                  <Link
                    to="/exchange?tab=lot-house"
                    className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline"
                  >
                    Create bundle lot
                  </Link>
                  <button
                    type="button"
                    onClick={onNotifyWatch}
                    disabled={watchPending || watched}
                    className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline disabled:text-text3 disabled:no-underline"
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
            <p className="mt-2 flex items-start gap-1.5 text-micro text-warn">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
              Intake is {intakeMeta(detail.intake_state).shortLabel} — buyback quotes are reduced and
              quota may be tighter than normal.
            </p>
          )}
        </div>
      </div>

      {detail.variants.length > 1 && (
        <div className="relative border-t border-line bg-canvas/35 px-4 py-3 md:px-5">
          <div className="mb-1.5 flex items-center justify-between">
            <span className="micro-label text-text3">
              Variants · {detail.variants.length} sibling SKUs
            </span>
            <span className="text-micro text-text3">Switch wear/edition without losing your place</span>
          </div>
          <div className="flex gap-1.5 overflow-x-auto pb-1 scrollbar-none">
            {detail.variants.map((variant) => {
              const active = variant.sku === detail.sku
              const label = [
                wearText(variant.wear),
                editionLabel(variant.edition ?? null) && variant.edition !== 'normal'
                  ? editionLabel(variant.edition ?? null)
                  : null,
              ]
                .filter(Boolean)
                .join(' · ')
              return (
                <Link
                  key={variant.sku}
                  to={`/vault/${encodeURIComponent(variant.sku)}`}
                  aria-current={active ? 'page' : undefined}
                  className={cn(
                    'flex shrink-0 items-center gap-2 rounded-control border px-2.5 py-1.5 text-micro transition-colors',
                    active
                      ? 'border-purple/55 bg-purple/15 text-lavender'
                      : 'border-line bg-surface/60 text-text2 hover:border-line-strong hover:text-text',
                  )}
                  title={itemDisplayName({ name: variant.name, sku: variant.sku })}
                >
                  <span className="font-medium capitalize">{label || 'Variant'}</span>
                  <span className="num text-text">{formatUsd(variant.sale_cents)}</span>
                  <span className="num text-micro text-text3">{variant.stock_units} left</span>
                </Link>
              )
            })}
          </div>
        </div>
      )}
    </section>
  )
}
