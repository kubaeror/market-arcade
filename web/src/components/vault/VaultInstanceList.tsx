import { useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { ShieldCheck, ShoppingCart, Sparkles, Tag } from 'lucide-react'

import type { VaultInstanceSummary, VaultItemDetail } from '../../api/types'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatView } from '../../lib/floatView'
import { formatFloatMicro, formatPercentBps, formatUsd } from '../../lib/format'
import { certificateTierLabel } from '../../lib/vault'
import { effectivePromoAvailableUnits } from '../../lib/availability'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  resolvedStickerName,
  stickerSlotsAllowed,
  stickerSlotsFree,
} from '../../lib/stickerSlots'
import { isItemTradable } from '../../lib/tradability'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { FloatBadges } from '../ui/FloatBadges'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'

function cheapestFirst(instances: VaultInstanceSummary[]): VaultInstanceSummary[] {
  return [...instances].sort(
    (a, b) => a.sale_cents - b.sale_cents || a.id.localeCompare(b.id),
  )
}

export function VaultInstanceList({
  detail,
  instances,
  onAdd,
  onBuy,
  onBuyMany,
}: {
  detail: VaultItemDetail
  instances: VaultInstanceSummary[]
  onAdd: (instance: VaultInstanceSummary) => void
  onBuy: (instance: VaultInstanceSummary) => void
  /** Multi-offer atomic buy-now selection (selected concrete instance offers). */
  onBuyMany?: (instances: VaultInstanceSummary[]) => void
}) {
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set())
  const selectAllRef = useRef<HTMLInputElement>(null)

  const tradable = isItemTradable(detail)
  const activePromo = tradable ? detail.promo : null
  const effectivePromoUnits = activePromo
    ? effectivePromoAvailableUnits({
        promo: activePromo,
        promo_available_units: detail.promo_available_units,
        stock_units: detail.stock_units,
        tradable: detail.tradable,
      })
    : null
  const promoExhausted = activePromo != null && (effectivePromoUnits ?? 0) <= 0
  const displayName = itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })

  const selectable = useMemo(
    () => (promoExhausted ? [] : instances),
    [instances, promoExhausted],
  )
  const selectedInstances = useMemo(
    () => instances.filter((instance) => selectedIds.has(instance.id)),
    [instances, selectedIds],
  )
  const selectedCount = selectedInstances.length
  const allSelected = selectable.length > 0 && selectedCount >= selectable.length
  const someSelected = selectedCount > 0 && !allSelected

  const selectableKey = selectable.map((instance) => instance.id).join('|')
  const [selectionKey, setSelectionKey] = useState(selectableKey)
  // Detail refresh/conflict refetch: keep ids that still exist, drop removed ones.
  if (selectionKey !== selectableKey) {
    setSelectionKey(selectableKey)
    const valid = new Set(selectable.map((instance) => instance.id))
    const next = new Set([...selectedIds].filter((id) => valid.has(id)))
    if (next.size !== selectedIds.size) {
      setSelectedIds(next)
    }
  }

  useEffect(() => {
    if (selectAllRef.current) {
      selectAllRef.current.indeterminate = someSelected
    }
  }, [someSelected])

  const toggleOffer = (id: string) => {
    setSelectedIds((current) => {
      const next = new Set(current)
      if (next.has(id)) {
        next.delete(id)
      } else {
        next.add(id)
      }
      return next
    })
  }

  const selectAllOffers = () => {
    if (allSelected) {
      setSelectedIds(new Set())
    } else {
      setSelectedIds(new Set(selectable.map((instance) => instance.id)))
    }
  }

  const selectCheapest = (qty: number) => {
    const target = Math.max(0, Math.min(selectable.length, Math.floor(qty)))
    if (target <= 0) {
      setSelectedIds(new Set())
      return
    }
    setSelectedIds(
      new Set(
        cheapestFirst(selectable)
          .slice(0, target)
          .map((instance) => instance.id),
      ),
    )
  }

  if (instances.length === 0) {
    return (
      <div className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
        No unique instances are in retail stock right now. Check back after the next Vault tick or
        watch the SKU for restock alerts.
      </div>
    )
  }

  const selectedTotalCents = selectedInstances.reduce(
    (sum, instance) => sum + instance.sale_cents,
    0,
  )
  const allTotalCents = instances.reduce((sum, instance) => sum + instance.sale_cents, 0)

  return (
    <div className="space-y-2">
      {onBuyMany && (
        <div
          className="space-y-2 rounded-card border border-line bg-bg/40 p-2.5"
          data-testid="vault-offer-selection"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label className="inline-flex items-center gap-2 text-micro font-medium text-text2">
              <input
                ref={selectAllRef}
                type="checkbox"
                checked={allSelected}
                disabled={selectable.length === 0}
                onChange={selectAllOffers}
                aria-label={`Select all ${instances.length} offers`}
                className="size-4 accent-lavender"
              />
              Select all {instances.length} offers
            </label>
            <div className="flex flex-wrap items-center gap-1.5">
              {selectedCount > 0 && (
                <Button
                  variant="ghost"
                  size="xs"
                  onClick={() => setSelectedIds(new Set())}
                >
                  Clear offer selection
                </Button>
              )}
              <span className="num text-micro text-text3">
                Selected {selectedCount} of {instances.length}
              </span>
            </div>
          </div>
          <div className="flex flex-wrap items-end gap-2">
            <div className="min-w-[170px] flex-1">
              <QuantityStepper
                value={selectedCount}
                min={0}
                max={Math.max(0, selectable.length)}
                onChange={selectCheapest}
                label="Offers to buy (cheapest first)"
                disabled={selectable.length === 0}
                showSlider={selectable.length > 5}
                quickMax={false}
              />
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              <Button
                variant="secondary"
                size="sm"
                disabled={selectedCount === 0}
                onClick={() => onBuyMany(selectedInstances)}
              >
                Buy {selectedCount} of {instances.length} · {formatUsd(selectedTotalCents)}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={selectable.length === 0}
                onClick={() => onBuyMany(selectable)}
              >
                Buy all {instances.length} · {formatUsd(allTotalCents)}
              </Button>
            </div>
          </div>
        </div>
      )}
      {instances.map((instance, index) => {
        const cert = instance.provenance.certificate
        const stickers = [...instance.stickers].sort((a, b) => a.slot - b.slot)
        const slotInfo = {
          category: detail.category,
          sticker_slots: instance.sticker_slots,
          sticker_slots_free: instance.sticker_slots_free,
          stickers: instance.stickers,
        }
        const stickerSlots = stickerSlotsAllowed(slotInfo)
        const freeStickerSlots = stickerSlotsFree(slotInfo)
        const variant = [wearLabel(instance.wear), editionLabel(instance.edition)]
          .filter(Boolean)
          .join(' · ')
        const floats = floatView({
          floatless: instance.floatless,
          float_micro: instance.float_micro,
          float_percentile_bps: instance.float_percentile_bps,
          float_tier: instance.float_tier,
          float_badges: instance.float_badges,
        })
        const showPattern = !floats.floatless
        const buyDisabled = promoExhausted
        const floatText =
          floats.float_micro != null ? formatFloatMicro(floats.float_micro) : null
        return (
          <article
            key={instance.id}
            className="card-surface flex flex-col gap-3 p-3 transition-colors hover:border-lavender/35 lg:flex-row lg:items-center"
            data-testid="vault-instance-row"
            data-instance-id={instance.id}
            data-offer-id={instance.offer_id ?? undefined}
            data-slot-id={instance.slot_id ?? undefined}
            data-owner-label={instance.owner_label ?? undefined}
            data-source={instance.source ?? undefined}
          >
            {onBuyMany && (
              <input
                type="checkbox"
                checked={selectedIds.has(instance.id)}
                disabled={buyDisabled}
                onChange={() => toggleOffer(instance.id)}
                aria-label={`Select ${displayName} offer ${index + 1}${
                  floatText ? ` (${floatText})` : ''
                }`}
                data-testid="vault-offer-checkbox"
                className="size-4 shrink-0 self-start accent-lavender lg:self-center"
              />
            )}
            <div
              className="relative flex h-20 w-full shrink-0 items-center justify-center overflow-hidden rounded-xl border border-line lg:w-28"
              style={{
                background: `radial-gradient(100% 100% at 50% 0%, ${detail.rarity_color}26, var(--color-hero-to) 72%)`,
              }}
            >
              <ItemImage
                image={detail.image}
                alt={displayName}
                className="size-full p-1.5"
                glowColor={detail.rarity_color}
              />
              {floats.float_micro != null && (
                <span className="num absolute bottom-1 left-1 rounded border border-line bg-black/65 px-1 text-micro text-text2">
                  {formatFloatMicro(floats.float_micro)}
                </span>
              )}
            </div>

            <div className="min-w-0 flex-1 space-y-1.5">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="text-xs font-semibold text-text">
                  {variant || detail.base_name}
                </span>
                {showPattern && instance.pattern_label && (
                  <Badge tone={instance.pattern_tier ? 'lavender' : 'neutral'}>
                    <Sparkles className="size-2.5" aria-hidden /> {instance.pattern_label}
                  </Badge>
                )}
                {showPattern && instance.pattern_seed != null && (
                  <span className="num text-micro text-text3">seed {instance.pattern_seed}</span>
                )}
                {instance.provenance.eligible && (
                  <Badge tone="info">
                    <ShieldCheck className="size-2.5" aria-hidden /> Pedigree
                  </Badge>
                )}
                {instance.provenance.featured && <Badge tone="lavender">Featured</Badge>}
                <FloatBadges
                  badges={floats.float_badges}
                  tier={floats.float_tier}
                  testId="vault-instance-float-badges"
                />
                {cert && (
                  <Badge tone="profit">
                    {certificateTierLabel(cert.tier)} · {formatPercentBps(cert.premium_bps, { signed: true, decimals: 1 })}
                  </Badge>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-micro text-text3">
                {floats.float_micro != null && (
                  <span className="num">
                    Float <span className="text-text2">{formatFloatMicro(floats.float_micro)}</span>
                  </span>
                )}
                <span>
                  Wear <span className="text-text2">{wearLabel(instance.wear) ?? '—'}</span>
                </span>
                {instance.offer_id != null && (
                  <span
                    className="num"
                    data-testid="vault-offer-meta"
                    title={`Offer #${instance.offer_id} · ${instance.owner_label ?? 'VAULT730 Store'} · ${instance.source ?? 'vault_house_retail'}`}
                  >
                    Offer #{instance.offer_id}
                    {instance.owner_label ? ` · ${instance.owner_label}` : ''}
                    {instance.source ? ` · ${instance.source}` : ''}
                  </span>
                )}
                {showPattern && (
                  <span>
                    Pattern seed{' '}
                    <span className="num text-text2">{instance.pattern_seed ?? '—'}</span>
                  </span>
                )}
                {stickerSlots > 0 && (
                  <span className="inline-flex items-center gap-1">
                    <Tag className="size-3" aria-hidden />
                    {stickers.length === 0 ? (
                      <span>
                        {freeStickerSlots === 1
                          ? '1 free sticker slot'
                          : `${freeStickerSlots} free sticker slots`}
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1">
                        {stickers.map((sticker) => (
                          <span
                            key={`${sticker.slot}-${sticker.sticker_sku}`}
                            title={`Slot ${sticker.slot + 1}: ${resolvedStickerName(sticker.sticker_sku, instance.sticker_previews)}`}
                            className="flex size-5 items-center justify-center rounded border border-line bg-raised text-micro font-semibold text-text2"
                          >
                            {sticker.slot + 1}
                          </span>
                        ))}
                        <span className="text-text3">
                          {stickers.length}/{stickerSlots}
                        </span>
                      </span>
                    )}
                  </span>
                )}
              </div>
            </div>

            <div className="flex shrink-0 flex-col items-end gap-1.5">
              <div className="text-right">
                <p className="num text-base font-bold text-text">{formatUsd(instance.sale_cents)}</p>
                <p className="num text-micro text-text3">
                  Steam ref {formatUsd(detail.reference_price_cents)}
                </p>
                <p className="num text-micro text-text3">
                  Buyback{' '}
                  {instance.buyback_cents != null ? (
                    <span className="text-lavender">{formatUsd(instance.buyback_cents)}</span>
                  ) : (
                    <span className="text-loss">Off</span>
                  )}
                </p>
              </div>
              {tradable && instance.promo_id && (
                <Badge tone="lavender" title={instance.promo_id}>
                  Promo price
                </Badge>
              )}
              <div className="flex items-center gap-1.5">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={buyDisabled}
                  onClick={() => onAdd(instance)}
                  leftIcon={<ShoppingCart className="size-3.5" />}
                  aria-label={`Add ${itemDisplayName({ name: detail.name, sku: detail.sku })} to cart`}
                >
                  Add
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={buyDisabled}
                  onClick={() => onBuy(instance)}
                >
                  {promoExhausted ? 'Promo sold out' : `Buy · ${formatUsd(instance.sale_cents)}`}
                </Button>
              </div>
            </div>
          </article>
        )
      })}
      {promoExhausted && (
        <p className="text-micro text-warn">
          The active promo allocation is exhausted. Instances return to standard shelf pricing on the
          next price refresh. <Link to="/vault?only_sale=1" className="underline">See other promos</Link>
        </p>
      )}
    </div>
  )
}
