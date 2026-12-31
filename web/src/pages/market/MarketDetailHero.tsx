import { Link } from 'react-router-dom'
import {
  ArrowLeft,
  ArrowLeftRight,
  ChevronRight,
  Crosshair,
  History,
  ShoppingBasket,
  Sparkles,
} from 'lucide-react'

import { itemDisplayName } from '../../lib/skuDisplay'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import {
  formatDiscountBps,
  formatFloatMicro,
  formatPercentBps,
  formatUsd,
} from '../../lib/format'
import { Badge, RarityPill } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { FloatBadges } from '../../components/ui/FloatBadges'
import { ItemImage } from '../../components/ui/ItemImage'
import { RarityBar } from '../../components/ui/RarityBar'
import { Sparkline } from '../../components/ui/Sparkline'
import { ChangeBadge } from '../../components/ui/Usd'
import { MarketBadges } from '../../components/market/MarketWidgets'
import { PriceFlash } from '../../components/ui/PriceFlash'
import { WatchlistButton } from '../../components/market/WatchlistButton'
import { PriceAlertControl } from '../../components/market/PriceAlertControl'
import { DetailStat } from './marketDetailParts'
import type { MarketDetailData, MarketDetailView } from './useMarketDetailPage'

export function MarketDetailHero({
  detail,
  view,
  watched,
  toggleWatchPending,
  onToggleWatch,
  onAddToBasket,
  onAutoBuy,
}: {
  detail: MarketDetailData
  view: MarketDetailView
  watched: boolean
  toggleWatchPending: boolean
  onToggleWatch: (sku: string, next: boolean) => void
  onAddToBasket: () => void
  onAutoBuy: () => void
}) {
  const {
    displayName,
    bestAsk,
    askQtyLabel,
    variantLine,
    currentVariantSku,
    reference,
    liveAsk,
    previewWear,
    previewEdition,
    floats,
    previewStickers,
    stickerSlots,
  } = view

  return (
    <>
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-micro text-text3">
        <Link to="/market" className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender">
          <ArrowLeft className="size-3.5" aria-hidden /> Market
        </Link>
        <ChevronRight className="size-3" aria-hidden />
        <Link
          to={`/market?category=${encodeURIComponent(detail.category)}`}
          className="transition-colors hover:text-lavender"
        >
          {detail.category_name}
        </Link>
        {detail.collection_name && (
          <>
            <ChevronRight className="size-3" aria-hidden />
            <span>{detail.collection_name}</span>
          </>
        )}
        <ChevronRight className="size-3" aria-hidden />
        <span className="max-w-[260px] truncate text-text2">{displayName}</span>
      </nav>

      <section
        className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card"
        style={{
          background: `radial-gradient(70% 110% at 8% 0%, ${detail.rarity_color}1c 0%, transparent 55%), var(--color-surface)`,
        }}
      >
        <div className="relative grid gap-5 p-4 md:grid-cols-[minmax(300px,420px)_minmax(0,1fr)] md:p-6">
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
            {detail.discount_vs_reference_bps != null && detail.discount_vs_reference_bps > 0 && (
              <span className="num absolute top-3 left-3 rounded-md bg-mint px-2 py-1 text-xs font-extrabold text-on-mint shadow-sm">
                {formatDiscountBps(detail.discount_vs_reference_bps)} vs Steam
              </span>
            )}
            <div className="absolute inset-x-3 bottom-3 flex items-end justify-between gap-2">
              <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
              {detail.sparkline.length > 1 && (
                <span className="w-20 rounded-md border border-line bg-black/45 px-1 py-0.5 backdrop-blur">
                  <Sparkline
                    data={detail.sparkline}
                    positive={(detail.change_24h_bps ?? 0) >= 0}
                    width={72}
                    height={22}
                  />
                </span>
              )}
            </div>
            <RarityBar color={detail.rarity_color} className="absolute inset-x-0 bottom-0" />
          </div>

          <div className="flex min-w-0 flex-col">
            <div className="flex flex-wrap items-center gap-2">
              <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
              <Badge tone="neutral">{detail.category_name}</Badge>
              {detail.collection_name && <Badge tone="outline">{detail.collection_name}</Badge>}
              {detail.provenance_eligible && <Badge tone="lavender">Pedigree eligible</Badge>}
              {detail.demand && (
                <Badge
                  tone={
                    detail.demand.label === 'heating'
                      ? 'profit'
                      : detail.demand.label === 'cooling'
                        ? 'loss'
                        : 'info'
                  }
                >
                  <Sparkles className="size-3" aria-hidden /> Demand {detail.demand.label}
                </Badge>
              )}
            </div>

            <h1 className="mt-2 text-[24px] leading-tight font-bold tracking-tight text-white md:text-[32px]">
              {displayName}
            </h1>
            {variantLine && <p className="mt-1 text-xs text-text2">{variantLine}</p>}

            <div className="mt-4 flex flex-wrap items-end gap-x-4 gap-y-2">
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">
                  {bestAsk != null ? 'Buy now · best ask' : 'Reference · no live ask'}
                </p>
                <p className="num text-[32px] leading-none font-extrabold tracking-tight text-white">
                  <PriceFlash valueCents={liveAsk}>{formatUsd(liveAsk)}</PriceFlash>
                </p>
                {askQtyLabel && (
                  <p
                    className="num mt-1.5 text-micro leading-tight font-semibold break-words text-mint"
                    title={`${askQtyLabel} — ${displayName}`}
                  >
                    {askQtyLabel}
                  </p>
                )}
              </div>
              <div className="pb-0.5">
                <p className="text-micro tracking-wide text-text3 uppercase">Steam reference</p>
                <p className="num text-sm text-text2 line-through decoration-text3/60">
                  {formatUsd(reference)}
                </p>
              </div>
              {detail.discount_vs_reference_bps != null && (
                <span
                  className={cn(
                    'num mb-0.5 rounded-md px-2 py-1 text-xs font-bold',
                    detail.discount_vs_reference_bps > 0
                      ? 'bg-mint/15 text-mint'
                      : 'bg-warn/15 text-warn',
                  )}
                >
                  {detail.discount_vs_reference_bps > 0 ? 'Below Steam' : 'Over Steam'}{' '}
                  {formatPercentBps(Math.abs(detail.discount_vs_reference_bps), { signed: false })}
                </span>
              )}
              <span className="mb-0.5">
                <ChangeBadge bps={detail.change_24h_bps} />
              </span>
            </div>

            <div className="mt-4 flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                size="md"
                onClick={onAddToBasket}
                leftIcon={<ShoppingBasket className="size-4" />}
              >
                Add to basket
              </Button>
              <Link
                to={`/trade?search=${encodeURIComponent(detail.base_name)}`}
                className={buttonClasses('secondary', 'md')}
              >
                <ArrowLeftRight className="size-4" aria-hidden /> Trade
              </Link>
              <WatchlistButton
                sku={detail.sku}
                displayName={displayName}
                watched={watched}
                pending={toggleWatchPending}
                onToggle={onToggleWatch}
                withLabel
                size="md"
              />
              <PriceAlertControl sku={detail.sku} displayName={displayName} />
              <Button
                variant="secondary"
                size="md"
                onClick={onAutoBuy}
                leftIcon={<Crosshair className="size-4" aria-hidden />}
                aria-label={`Auto-Buy (Sniper) rules for ${displayName}`}
              >
                Auto-Buy
              </Button>
              <Link
                to={`/tape?sku=${encodeURIComponent(detail.sku)}`}
                className={buttonClasses('ghost', 'md')}
              >
                <History className="size-4" aria-hidden /> View tape
              </Link>
            </div>

            <div className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-4">
              <DetailStat label="Wear">
                <span className="text-text">
                  {previewWear ? wearLabel(previewWear) ?? previewWear : '—'}
                </span>
              </DetailStat>
              <DetailStat label="Edition">
                <span className="text-text">
                  {previewEdition ? editionLabel(previewEdition) ?? previewEdition : '—'}
                </span>
              </DetailStat>
              <DetailStat label="Float">
                <span className="text-text">
                  {floats.floatless
                    ? 'Floatless'
                    : floats.float_micro != null
                      ? formatFloatMicro(floats.float_micro)
                      : 'Range'}
                </span>
              </DetailStat>
              <DetailStat label="Stickers">
                <span className="text-text">
                  {stickerSlots > 0 ? `${previewStickers.length}/${stickerSlots}` : '—'}
                </span>
              </DetailStat>
            </div>

            <FloatBadges
              badges={floats.float_badges}
              tier={floats.float_tier}
              testId="market-detail-float-badges"
              className="mt-2"
            />

            {previewStickers.length > 0 && (
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                {previewStickers.map((sticker) => (
                  <span
                    key={`${sticker.slot}:${sticker.sticker_sku}`}
                    title={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                    className="inline-flex items-center gap-1.5 rounded-md border border-line bg-canvas/60 px-1.5 py-0.5 text-micro text-text2"
                  >
                    {sticker.image ? (
                      <img
                        src={`/images/${encodeURIComponent(sticker.image)}`}
                        alt=""
                        loading="lazy"
                        className="size-4 object-contain"
                      />
                    ) : null}
                    <span className="max-w-[160px] truncate">
                      {itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                    </span>
                  </span>
                ))}
              </div>
            )}

            {detail.description && (
              <p className="mt-3 max-w-3xl text-xs leading-relaxed text-text2">{detail.description}</p>
            )}

            <div className="mt-3 border-t border-line pt-3">
              <MarketBadges item={detail} />
            </div>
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
                const active = variant.sku === currentVariantSku
                const label = [
                  wearLabel(variant.wear),
                  variant.edition && variant.edition !== 'normal'
                    ? editionLabel(variant.edition)
                    : null,
                ]
                  .filter(Boolean)
                  .join(' · ')
                const price = variant.best_ask_cents ?? variant.reference_price_cents
                return (
                  <Link
                    key={variant.sku}
                    to={`/market/${encodeURIComponent(variant.sku)}`}
                    aria-current={active ? 'page' : undefined}
                    className={cn(
                      'flex shrink-0 items-center gap-2 rounded-full border px-2.5 py-1.5 text-micro transition-colors',
                      active
                        ? 'border-purple/55 bg-purple/15 text-lavender'
                        : 'border-line bg-surface/60 text-text2 hover:border-line-strong hover:text-text',
                    )}
                    title={itemDisplayName({ name: variant.name, sku: variant.sku })}
                  >
                    <span className="font-medium">{label || 'Variant'}</span>
                    {variant.best_ask_cents == null && (
                      <span className="text-micro text-text3">no ask</span>
                    )}
                    <span className="num text-text">{formatUsd(price)}</span>
                  </Link>
                )
              })}
            </div>
          </div>
        )}
      </section>
    </>
  )
}
