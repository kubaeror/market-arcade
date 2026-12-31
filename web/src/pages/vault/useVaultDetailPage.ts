import { useMemo, useState } from 'react'
import { useParams } from 'react-router-dom'

import { errorMessage } from '../../api/client'
import type { VaultInstanceSummary, VaultItemSummary } from '../../api/types'
import { useVaultCart } from '../../context/vaultCart'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useToggleWatchlist, useWatchlist } from '../../hooks/queries'
import { useVaultIntake, useVaultItemDetail } from '../../hooks/vaultQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatDisplayText } from '../../lib/floatView'
import { itemDisplayName } from '../../lib/skuDisplay'
import { buybackBlockedReason, isBuybackBlocked, promotionProgress } from '../../lib/vault'
import { sellCandidateFromInventory } from '../../lib/sell'
import { NON_TRADABLE_REASON, isItemTradable } from '../../lib/tradability'
import { isAvailableForNonMarket } from '../../lib/locks'
import { useToast } from '../../components/ui/ToastContext'
import type { BuyNowTarget } from '../../components/vault/VaultBuyNowModal'
import {
  isBulkUnique,
  maxOrderableQty,
  vaultCartLineKind,
  vaultVariantLine,
} from '../../components/vault/vaultCardHelpers'

export function instanceVariantLine(instance: VaultInstanceSummary): string {
  const floatText = floatDisplayText({
    floatless: instance.floatless,
    float_micro: instance.float_micro,
  })
  return [
    wearLabel(instance.wear),
    editionLabel(instance.edition),
    floatText ? `float ${floatText}` : null,
  ]
    .filter(Boolean)
    .join(' · ')
}

export function useVaultDetailPage() {
  const { sku } = useParams<{ sku: string }>()
  const detailQuery = useVaultItemDetail(sku)
  const intakeQuery = useVaultIntake({ per_page: 1 })
  const worldTimeMs = useWorldNow()
  const cart = useVaultCart()
  const toast = useToast()
  const watchlist = useWatchlist(true)
  const toggleWatch = useToggleWatchlist()
  const inventoryQuery = useInventoryList(
    { group_by: 'none', search: sku ?? '' },
    Boolean(sku),
  )
  const [qty, setQty] = useState(1)
  const [buyTarget, setBuyTarget] = useState<BuyNowTarget | null>(null)
  const [sellOpen, setSellOpen] = useState(false)

  useResetOnChange(sku, () => {
    setQty(1)
  })

  const detail = detailQuery.data
  const ownedEntries = useMemo(
    () =>
      (inventoryQuery.data?.items ?? []).filter((item) => item.sku === (detail?.sku ?? sku ?? '')),
    [inventoryQuery.data?.items, detail?.sku, sku],
  )
  const sellCandidates = useMemo(
    () => ownedEntries.map(sellCandidateFromInventory),
    [ownedEntries],
  )
  const sellableCandidates = useMemo(
    () =>
      sellCandidates.filter(
        (candidate) =>
          isAvailableForNonMarket(candidate, worldTimeMs) && isItemTradable(candidate),
      ),
    [sellCandidates, worldTimeMs],
  )
  const ownedUnits = useMemo(
    () => sellCandidates.reduce((sum, candidate) => sum + candidate.available, 0),
    [sellCandidates],
  )

  const displayName = detail
    ? itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })
    : ''
  const watched = detail ? (watchlist.data?.items ?? []).includes(detail.sku) : false
  const variantLine = detail ? vaultVariantLine(detail) : ''
  const discount = detail?.discount_vs_reference_bps ?? 0
  const orderable = detail ? maxOrderableQty(detail) : 0
  const effectiveQty = Math.min(Math.max(1, qty), Math.max(1, orderable))
  const soldOut = orderable <= 0
  const blocked = detail ? isBuybackBlocked(detail.intake_state, detail.category_state) : false
  const blockedReason = detail
    ? buybackBlockedReason(detail.intake_state, detail.category_state)
    : null
  const sellDisabledReason = !detail
    ? null
    : !isItemTradable(detail)
      ? NON_TRADABLE_REASON
      : blockedReason ??
        (sellableCandidates.length === 0 ? 'All owned copies are locked on Vault/Trade or listed in open orders.' : null)
  const quota = detail?.quota ?? intakeQuery.data?.user_quota ?? null
  const quotaReset = detail?.quota?.reset_at_ms ?? intakeQuery.data?.quota_reset_at_ms ?? null
  const categoryStatus = detail
    ? intakeQuery.data?.categories.find(
        (category) => category.category === detail.category,
      )
    : undefined
  const promo = detail && isItemTradable(detail) ? detail.promo : null
  const promoProgress = promo ? promotionProgress(promo.qty_sold, promo.qty_limit) : 0

  const onToggleWatch = (targetSku: string, next: boolean) => {
    if (toggleWatch.isPending) {
      return
    }
    toggleWatch.mutate(
      { sku: targetSku, watched: next },
      {
        onSuccess: (data) =>
          toast.success(
            (data.toggle?.watched ?? next)
              ? 'Added to your watchlist.'
              : 'Removed from your watchlist.',
            'Watchlist',
          ),
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const addStackToCart = () => {
    if (!detail || soldOut) {
      return
    }
    cart.addStack({
      sku: detail.sku,
      kind: vaultCartLineKind(detail),
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine,
      unitPriceCents: detail.sale_cents,
      stockLimit: orderable,
      promoId: promo?.id ?? null,
      qty: effectiveQty,
    })
    toast.success(
      `${displayName} ×${effectiveQty} added to your VAULT730 cart.`,
      'Added to cart',
    )
  }

  const buyStackNow = () => {
    if (!detail || soldOut) {
      return
    }
    setBuyTarget({
      sku: detail.sku,
      qty: effectiveQty,
      unitPriceCents: detail.sale_cents,
      expectedGeneration: detail.offer_generation ?? null,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine,
      bulk: isBulkUnique(detail),
    })
  }

  const addInstanceToCart = (instance: VaultInstanceSummary) => {
    if (!detail) {
      return
    }
    cart.addInstance({
      sku: detail.sku,
      instanceId: instance.id,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine: instanceVariantLine(instance),
      unitPriceCents: instance.sale_cents,
      promoId: isItemTradable(detail) ? instance.promo_id : null,
      offerId: instance.offer_id ?? null,
      expectedGeneration: detail.offer_generation ?? null,
    })
    const floatText = floatDisplayText({
      floatless: instance.floatless,
      float_micro: instance.float_micro,
    })
    toast.success(
      `${displayName}${floatText ? ` (${floatText})` : ''} added to your VAULT730 cart.`,
      'Added to cart',
    )
  }

  const buyInstanceNow = (instance: VaultInstanceSummary) => {
    if (!detail) {
      return
    }
    setBuyTarget({
      sku: detail.sku,
      instanceId: instance.id,
      qty: 1,
      unitPriceCents: instance.sale_cents,
      offerId: instance.offer_id ?? null,
      expectedGeneration: detail.offer_generation ?? null,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine: instanceVariantLine(instance),
    })
  }

  const buyInstancesNow = (selected: VaultInstanceSummary[]) => {
    if (!detail || selected.length === 0) {
      return
    }
    const lines = selected.map((instance) => ({
      sku: detail.sku,
      instanceId: instance.id,
      qty: 1,
      unitPriceCents: instance.sale_cents,
      offerId: instance.offer_id ?? null,
      expectedGeneration: detail.offer_generation ?? null,
      variantLine: instanceVariantLine(instance),
      name: displayName,
    }))
    setBuyTarget({
      sku: detail.sku,
      instanceId: selected.length === 1 ? selected[0]!.id : null,
      qty: selected.length,
      unitPriceCents: selected[0]?.sale_cents ?? detail.sale_cents,
      offerId: selected.length === 1 ? (selected[0]?.offer_id ?? null) : null,
      expectedGeneration: detail.offer_generation ?? null,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine: lines[0]?.variantLine ?? variantLine,
      lines,
    })
  }

  const notifyWatch = () => {
    if (!detail || toggleWatch.isPending || watched) {
      return
    }
    onToggleWatch(detail.sku, true)
  }

  const quickBuy = (item: VaultItemSummary, quickQty = 1) => {
    if (maxOrderableQty(item) <= 0) {
      return
    }
    setBuyTarget({
      sku: item.sku,
      qty: Math.min(Math.max(1, quickQty), maxOrderableQty(item)),
      unitPriceCents: item.sale_cents,
      name: item.name,
      image: item.image,
      rarityColor: item.rarity_color,
      variantLine: vaultVariantLine(item),
      bulk: isBulkUnique(item),
    })
  }

  const closeBuyNow = () => setBuyTarget(null)
  const closeSell = () => setSellOpen(false)

  return {
    detailQuery,
    detail,
    worldTimeMs,
    cart,
    watchlist,
    toggleWatch,
    displayName,
    watched,
    variantLine,
    discount,
    orderable,
    effectiveQty,
    qty,
    setQty,
    blocked,
    sellDisabledReason,
    quota,
    quotaReset,
    categoryStatus,
    promo,
    promoProgress,
    sellCandidates,
    sellableCandidates,
    ownedUnits,
    buyTarget,
    sellOpen,
    setSellOpen,
    closeBuyNow,
    closeSell,
    onToggleWatch,
    addStackToCart,
    buyStackNow,
    addInstanceToCart,
    buyInstanceNow,
    buyInstancesNow,
    notifyWatch,
    quickBuy,
  }
}

export type VaultDetailPageModel = ReturnType<typeof useVaultDetailPage>
