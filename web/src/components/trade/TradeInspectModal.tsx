import { useEffect, useMemo } from 'react'
import { useQuery } from '@tanstack/react-query'
import { ChevronLeft, ChevronRight, Layers, ShieldCheck, Star } from 'lucide-react'

import { itemSystemsApi, marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type { StickerPreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionText, patternTierLabel, wearText } from '../../lib/enumLabels'
import { floatView } from '../../lib/floatView'
import { formatFloatMicro, formatPercentBps, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { certificateTierLabel } from '../../lib/vault'
import { itemDisplayName } from '../../lib/skuDisplay'
import { stickerIneligibleReason, stickerSlotsAllowed } from '../../lib/stickerSlots'
import type { TradeCardData } from '../../lib/trade'
import { lockAriaLabel, lockFullLabel } from '../../lib/locks'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { Sparkline } from '../ui/Sparkline'

const WEAR_SEGMENTS = [
  { code: 'FN', label: 'Factory New', from: 0, to: 0.07, color: '#4ade80' },
  { code: 'MW', label: 'Minimal Wear', from: 0.07, to: 0.15, color: '#86efac' },
  { code: 'FT', label: 'Field-Tested', from: 0.15, to: 0.38, color: '#fbbf24' },
  { code: 'WW', label: 'Well-Worn', from: 0.38, to: 0.45, color: '#fb923c' },
  { code: 'BS', label: 'Battle-Scarred', from: 0.45, to: 1, color: '#f87171' },
] as const

function FloatBar({
  floatMicro,
  floatless,
  wear,
}: {
  floatMicro: number | null | undefined
  floatless: boolean
  wear: string | null
}) {
  if (floatless) {
    return (
      <p className="text-body-lg text-text3">
        Floatless item — no individual float{wear ? ` · ${wearText(wear)}` : ''}.
      </p>
    )
  }
  if (floatMicro == null) {
    return (
      <p className="text-body-lg text-text3">
        No individual float for stack items{wear ? ` · ${wearText(wear)}` : ''}.
      </p>
    )
  }
  const exact = floatMicro / 1_000_000
  const markerPercent = Math.max(0, Math.min(100, exact * 100))
  return (
    <div className="space-y-1.5" data-testid="trade-inspect-float-bar">
      <div className="flex items-center justify-between gap-2">
        <span className="text-micro tracking-wide text-text3 uppercase">Float</span>
        <span className="num text-xs font-semibold text-white">{formatFloatMicro(floatMicro)}</span>
      </div>
      <div className="relative h-2.5 w-full overflow-hidden rounded-full bg-canvas">
        <div className="flex h-full w-full">
          {WEAR_SEGMENTS.map((segment) => (
            <span
              key={segment.code}
              style={{
                width: `${(segment.to - segment.from) * 100}%`,
                background: segment.color,
              }}
              className="h-full opacity-80"
              title={`${segment.code} ${segment.label} ${segment.from.toFixed(2)}–${segment.to.toFixed(2)}`}
            />
          ))}
        </div>
        <span
          aria-hidden
          className="absolute top-1/2 h-4 w-0.5 -translate-x-1/2 -translate-y-1/2 rounded bg-white shadow-[0_0_0_1px_rgba(0,0,0,0.6)]"
          style={{ left: `${markerPercent}%` }}
        />
      </div>
      <div className="num flex flex-wrap gap-x-2 gap-y-0.5 text-micro text-text3">
        {WEAR_SEGMENTS.map((segment) => (
          <span key={segment.code}>
            {segment.code} {segment.from.toFixed(2)}
            {segment.to < 1 ? `–${segment.to.toFixed(2)}` : '+'}
          </span>
        ))}
      </div>
    </div>
  )
}

function StickerSlots({
  stickers,
  slots,
  ineligibleReason,
}: {
  stickers: StickerPreview[]
  slots: number
  ineligibleReason: string | null
}) {
  if (slots <= 0) {
    return (
      <p className="text-body-lg text-text3" data-testid="trade-inspect-stickers">
        {ineligibleReason ?? 'Only weapon skins can hold stickers'}
      </p>
    )
  }
  const bySlot = new Map(stickers.map((sticker) => [sticker.slot, sticker]))
  return (
    <div className="grid grid-cols-2 gap-2" data-testid="trade-inspect-stickers">
      {Array.from({ length: slots }, (_, slot) => slot).map((slot) => {
        const sticker = bySlot.get(slot)
        return (
          <div
            key={slot}
            className={cn(
              'flex min-w-0 items-center gap-2 rounded-inner border p-2',
              sticker ? 'border-line bg-bg/45' : 'border-dashed border-line/70 bg-bg/20',
            )}
          >
            <span className="flex size-8 shrink-0 items-center justify-center rounded-md border border-line bg-canvas/70 p-1">
              {sticker ? (
                <ItemImage
                  image={sticker.image}
                  alt={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                  className="size-full"
                />
              ) : (
                <span className="text-micro text-text3">—</span>
              )}
            </span>
            <div className="min-w-0 flex-1">
              {sticker ? (
                <>
                  <p
                    className="truncate text-body-lg font-medium text-text"
                    title={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                  >
                    {itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                  </p>
                  <p className="num text-micro text-text3">
                    Slot {slot + 1}
                    {sticker.value_cents != null && sticker.value_cents > 0
                      ? ` · ${formatUsd(sticker.value_cents)}`
                      : ''}
                  </p>
                </>
              ) : (
                <p className="text-micro text-text3">Empty slot {slot + 1}</p>
              )}
            </div>
          </div>
        )
      })}
    </div>
  )
}

export interface TradeInspectModalProps {
  open: boolean
  item: TradeCardData | null
  items: TradeCardData[]
  index: number
  worldTimeMs?: number
  onIndexChange: (nextIndex: number) => void
  onClose: () => void
}

/** CS.MONEY-style item inspection modal with float bar, stickers, pedigree and chart. */
export function TradeInspectModal({
  open,
  item,
  items,
  index,
  worldTimeMs = 0,
  onIndexChange,
  onClose,
}: TradeInspectModalProps) {
  const instanceId = item?.kind === 'instance' ? item.instance_id : null
  const sku = item?.sku ?? ''
  const pedigreeQuery = useQuery({
    queryKey: queryKeys.pedigree(instanceId ?? ''),
    queryFn: () => itemSystemsApi.pedigree(instanceId ?? ''),
    enabled: open && Boolean(instanceId),
    staleTime: 5_000,
  })
  const candlesQuery = useQuery({
    queryKey: queryKeys.market.candles(sku, '1h'),
    queryFn: () => marketApi.candles(sku, '1h', 48),
    enabled: open && Boolean(sku),
    staleTime: 5_000,
  })

  const canNavigate = items.length > 1
  const previous = () => {
    if (!canNavigate) {
      return
    }
    onIndexChange((index - 1 + items.length) % items.length)
  }
  const next = () => {
    if (!canNavigate) {
      return
    }
    onIndexChange((index + 1) % items.length)
  }

  useEffect(() => {
    if (!open || items.length === 0) {
      return
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'ArrowLeft') {
        event.preventDefault()
        onIndexChange((index - 1 + items.length) % items.length)
      } else if (event.key === 'ArrowRight') {
        event.preventDefault()
        onIndexChange((index + 1) % items.length)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, index, items.length, onIndexChange])

  const closes = useMemo(
    () => (candlesQuery.data?.items ?? []).map((candle) => candle.close_cents),
    [candlesQuery.data?.items],
  )
  if (!item) {
    return null
  }
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
  const wearLabel = item.wear ? (wearText(item.wear) ?? null) : null
  const editionLabel = item.edition && item.edition !== 'normal' ? editionText(item.edition) : null
  const reference = item.reference_price_cents ?? null
  const discount = item.discount_vs_reference_bps ?? 0
  const pedigree = pedigreeQuery.data
  const floats = floatView({
    floatless: item.floatless,
    float_micro: item.float_micro,
  })
  const quantityKind = item.kind === 'stack' || item.kind === 'bulk'

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={displayName}
      description={[item.rarity_name ?? item.rarity ?? '', item.collection_name, item.category_name]
        .filter(Boolean)
        .join(' · ')}
      size="full"
      className="motion-reduce:animate-none"
      footer={
        <div className="flex w-full items-center justify-between gap-2">
          <button
            type="button"
            onClick={previous}
            disabled={!canNavigate}
            aria-label="Previous item"
            className="inline-flex h-8 items-center gap-1 rounded-control border border-line bg-bg/50 px-2.5 text-xs text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
          >
            <ChevronLeft className="size-4" aria-hidden /> Previous
          </button>
          <span className="num text-body-lg text-text3">
            {canNavigate ? `${index + 1} / ${items.length} · ` : ''}← / → to browse
          </span>
          <button
            type="button"
            onClick={next}
            disabled={!canNavigate}
            aria-label="Next item"
            className="inline-flex h-8 items-center gap-1 rounded-control border border-line bg-bg/50 px-2.5 text-xs text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
          >
            Next <ChevronRight className="size-4" aria-hidden />
          </button>
        </div>
      }
    >
      <div className="grid gap-5 lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]" data-testid="trade-inspect-modal">
        <div className="space-y-3">
          <div
            className="flex aspect-[4/3] w-full items-center justify-center overflow-hidden rounded-panel border border-line"
            style={{
              background: `radial-gradient(80% 75% at 50% 38%, ${item.rarity_color}2e, rgba(28,26,36,0.8) 78%)`,
            }}
          >
            <ItemImage
              image={item.image}
              alt={displayName}
              className="size-full p-5"
              glowColor={item.rarity_color}
              eager
            />
          </div>
          <div className="flex flex-wrap gap-1.5 text-body-lg">
            {wearLabel && (
              <span className="rounded-full border border-line bg-bg/50 px-2 py-1 text-text2">
                {wearLabel}
              </span>
            )}
            {editionLabel && (
              <span className="rounded-full border border-line bg-bg/50 px-2 py-1 text-text2">
                {editionLabel}
              </span>
            )}
            {quantityKind && (
              <span className="num inline-flex items-center gap-1 rounded-full border border-line bg-bg/50 px-2 py-1 text-text2">
                <Layers className="size-3" aria-hidden /> ×{item.qty}
              </span>
            )}
            {lockFullLabel(item, worldTimeMs) && (
              <span
                className="rounded-full border border-warn/40 bg-warn/10 px-2 py-1 text-warn"
                title={lockAriaLabel(item, worldTimeMs) ?? undefined}
              >
                {lockFullLabel(item, worldTimeMs)}
              </span>
            )}
          </div>
          <div className="rounded-panel border border-line bg-bg/35 p-3">
            <FloatBar
              floatMicro={floats.float_micro}
              floatless={floats.floatless}
              wear={item.wear}
            />
          </div>
        </div>

        <div className="space-y-4">
          <section className="grid grid-cols-2 gap-2" aria-label="Price">
            <div className="rounded-card border border-line bg-bg/40 p-2.5">
              <p className="text-micro tracking-wide text-text3 uppercase">Partner price</p>
              <p className="num mt-1 text-lg font-bold text-white">{formatUsd(item.price_cents)}</p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 p-2.5">
              <p className="text-micro tracking-wide text-text3 uppercase">Steam reference</p>
              <p className="num mt-1 text-sm font-semibold text-text">
                {reference != null ? formatUsd(reference) : '—'}
              </p>
              {reference != null && reference !== item.price_cents && (
                <p
                  className={cn(
                    'num mt-0.5 text-micro',
                    item.price_cents < reference ? 'text-mint' : 'text-text2',
                  )}
                >
                  {item.price_cents < reference ? 'Below Steam' : 'Above Steam'}
                  {discount !== 0
                    ? ` · ${formatPercentBps(Math.abs(discount), { signed: false, decimals: 1 })}`
                    : ''}
                </p>
              )}
            </div>
            {item.fvm_cents != null && (
              <div className="rounded-card border border-line bg-bg/40 p-2.5">
                <p className="text-micro tracking-wide text-text3 uppercase">Fair value (FVM)</p>
                <p className="num mt-1 text-sm font-semibold text-text">{formatUsd(item.fvm_cents)}</p>
              </div>
            )}
            {quantityKind && (
              <div className="rounded-card border border-line bg-bg/40 p-2.5">
                <p className="text-micro tracking-wide text-text3 uppercase">
                  {item.kind === 'bulk' ? 'Bulk quantity' : 'Stack quantity'}
                </p>
                <p className="num mt-1 text-sm font-semibold text-text">×{item.qty}</p>
              </div>
            )}
          </section>

          {!floats.floatless &&
            (item.pattern_tier || item.pattern_label || item.pattern_seed != null) && (
            <section className="rounded-panel border border-line bg-bg/35 p-3">
              <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">
                Pattern / phase
              </h3>
              <p className="mt-1 flex flex-wrap items-center gap-2 text-xs text-text">
                {item.pattern_label ?? patternTierLabel(item.pattern_tier) ?? 'Pattern'}
                {item.pattern_tier && (
                  <span className="rounded-full border border-line px-1.5 py-0.5 text-micro text-text2">
                    {patternTierLabel(item.pattern_tier)}
                  </span>
                )}
                {item.pattern_seed != null && (
                  <span className="num text-micro text-text3">seed {item.pattern_seed}</span>
                )}
              </p>
            </section>
          )}

          <section>
            <h3 className="mb-1.5 flex items-center gap-1 text-micro font-semibold tracking-wide text-text3 uppercase">
              <Star className="size-3" aria-hidden /> Stickers
            </h3>
            <StickerSlots
              stickers={item.stickers}
              slots={stickerSlotsAllowed(item)}
              ineligibleReason={stickerIneligibleReason(item)}
            />
          </section>

          <section className="rounded-panel border border-line bg-bg/35 p-3">
            <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">
              Mini price history
            </h3>
            {candlesQuery.isLoading && !candlesQuery.data ? (
              <p className="mt-2 text-body-lg text-text3">Loading candles…</p>
            ) : candlesQuery.isError ? (
              <p className="mt-2 text-body-lg text-text3">Price history is unavailable right now.</p>
            ) : closes.length < 2 ? (
              <p className="mt-2 text-body-lg text-text3">Not enough candles yet.</p>
            ) : (
              <div className="mt-2">
                <Sparkline
                  data={closes}
                  width={260}
                  height={64}
                  className="h-16 w-full"
                  positive={(candlesQuery.data?.fvm_cents ?? closes[closes.length - 1]) >= closes[0]}
                  ariaLabel={`Mini price history for ${displayName} with ${closes.length} hourly candles`}
                />
                <p className="num mt-1 text-micro text-text3">
                  Last close {formatUsd(closes[closes.length - 1])}
                  {candlesQuery.data?.reference_price_cents != null
                    ? ` · reference ${formatUsd(candlesQuery.data.reference_price_cents)}`
                    : ''}
                </p>
              </div>
            )}
          </section>

          {item.kind === 'instance' && instanceId && (
            <section
              className="rounded-panel border border-line bg-bg/35 p-3"
              data-testid="trade-inspect-pedigree"
            >
              <h3 className="flex items-center gap-1 text-micro font-semibold tracking-wide text-text3 uppercase">
                <ShieldCheck className="size-3" aria-hidden /> Provenance / pedigree
              </h3>
              {pedigreeQuery.isLoading && !pedigree ? (
                <p className="mt-2 text-body-lg text-text3">Loading pedigree…</p>
              ) : pedigreeQuery.isError ? (
                <p className="mt-2 text-body-lg text-text3">
                  Pedigree data is not available for this item.
                </p>
              ) : pedigree ? (
                <div className="mt-2 space-y-2">
                  <p className="num flex flex-wrap gap-x-3 gap-y-1 text-body-lg text-text2">
                    <span>{pedigree.eligible ? 'Eligible' : 'Not eligible'}</span>
                    {pedigree.certificate && (
                      <span className="text-mint">
                        {certificateTierLabel(pedigree.certificate.tier)}
                      </span>
                    )}
                    {pedigree.premium_bps > 0 && (
                      <span>Premium {formatPercentBps(pedigree.premium_bps, { decimals: 1 })}</span>
                    )}
                    <span>{pedigree.entries.length} entries</span>
                  </p>
                  {pedigree.entries.length > 0 && (
                    <ul className="space-y-1">
                      {pedigree.entries.slice(-5).reverse().map((entry) => (
                        <li
                          key={entry.seq}
                          className="flex items-baseline justify-between gap-2 rounded-md border border-line/70 bg-surface/60 px-2 py-1 text-micro"
                        >
                          <span className="text-text2">
                            {humanizeKey(entry.kind)}
                            {entry.note ? ` · ${entry.note}` : ''}
                          </span>
                          <span className="num shrink-0 text-text3">
                            {formatWorldTime(entry.at_ms)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              ) : null}
            </section>
          )}
        </div>
      </div>
    </Modal>
  )
}
