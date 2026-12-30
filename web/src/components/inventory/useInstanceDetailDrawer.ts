import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'

import type { InventoryItem, StickerScrapeResultResponse } from '../../api/types'
import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useCreditSummary } from '../../hooks/creditQueries'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatDisplayText, floatView } from '../../lib/floatView'
import {
  isListedOrEscrowed,
  lockBlockedReason,
  lockStateFor,
} from '../../lib/locks'
import { NON_TRADABLE_REASON, isItemNonTradable } from '../../lib/tradability'
import {
  stickerIneligibleReason,
  stickerSlotsAllowed,
  stickerSlotsFree,
} from '../../lib/stickerSlots'
import { shortRef } from '../../lib/actorLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { certificateTierLabel } from '../../lib/vault'
import type { CollateralStatus } from './InstanceOverviewTab'

export type DrawerTab = 'overview' | 'pedigree' | 'actions'

export type InstanceLockState = ReturnType<typeof lockStateFor>

export interface InstanceDetailDerived {
  displayName: string
  floats: ReturnType<typeof floatView>
  variantLine: string
  pnlPositive: boolean
  pnlNegative: boolean
  cert: NonNullable<InventoryItem['certificate']> | null
  stickerDisabledReason: string | null
  certifyDisabledReason: string | null
}

export interface InstanceDetailDrawerProps {
  open: boolean
  entry: InventoryItem | null
  lockers: Array<{ id: string; name: string }>
  worldTimeMs: number
  onClose: () => void
  onSell: (entry: InventoryItem) => void
  onMove: (entry: InventoryItem) => void
  onApplySticker: (entry: InventoryItem) => void
  onCertify: (entry: InventoryItem) => void
  onStickerScraped?: (result: StickerScrapeResultResponse) => void
}

export function useInstanceDetailDrawer({
  open,
  entry,
  worldTimeMs,
}: {
  open: boolean
  entry: InventoryItem | null
  worldTimeMs: number
}) {
  const [tab, setTab] = useState<DrawerTab>('overview')
  const entryKey = entry ? `${entry.kind}:${entry.id}` : ''

  useResetOnChange(entryKey, () => {
    setTab('overview')
  })

  const isInstance = entry?.kind === 'instance'
  const instanceId = entry?.instance_id ?? (isInstance ? entry?.id : null) ?? ''
  const isStack = entry?.kind === 'stack'
  const tradable = entry ? !isItemNonTradable(entry) : true
  const lockState = lockStateFor(entry, worldTimeMs)
  const listed = isListedOrEscrowed(entry)
  const vaultDisabledReason = !tradable
    ? NON_TRADABLE_REASON
    : listed
      ? 'Listed in open order — cancel the order to unlock this item.'
      : lockState.nonMarket
        ? lockBlockedReason(entry, 'non_market', worldTimeMs)
        : null
  const marketDisabledReason = !tradable
    ? NON_TRADABLE_REASON
    : listed
      ? 'Listed in open order — cancel the order to unlock this item.'
      : lockState.market
        ? lockBlockedReason(entry, 'market', worldTimeMs)
        : null
  const stickerLockReason =
    listed
      ? 'Listed in open order'
      : lockState.nonMarket
        ? lockBlockedReason(entry, 'non_market', worldTimeMs)
        : null
  const stickerCount = entry?.stickers?.length ?? 0
  const stickerSlots = entry ? stickerSlotsAllowed(entry) : 0
  const stickerEligible = isInstance && stickerSlots > 0
  const freeSlots = entry ? stickerSlotsFree(entry) : 0
  const ineligibleStickerReason =
    isInstance && entry && stickerSlots <= 0
      ? stickerIneligibleReason(entry) ?? 'Only weapon skins can hold stickers'
      : null
  const needsCreditCheck = Boolean(open && isInstance && stickerCount > 0)
  const creditQuery = useCreditSummary(needsCreditCheck)
  const collateralStatus: CollateralStatus = !needsCreditCheck || creditQuery.data
    ? 'known'
    : creditQuery.isError
      ? 'error'
      : 'pending'
  const isCollateral = Boolean(
    creditQuery.data?.summary.collateral.some(
      (item) => item.kind === 'instance' && item.id === instanceId,
    ),
  )
  const retryCollateralCheck = () => {
    void creditQuery.refetch()
  }
  const stackTradesQuery = useQuery({
    queryKey: queryKeys.market.trades(entry?.sku ?? '', { limit: 8 }),
    queryFn: () => marketApi.trades(entry?.sku ?? '', { limit: 8 }),
    enabled: open && isStack && Boolean(entry?.sku) && tab === 'pedigree',
    staleTime: 5_000,
  })

  const derived = entry
    ? (() => {
        const displayName = itemDisplayName({ name: entry.name, base_name: entry.base_name, sku: entry.sku, base_id: entry.base_id })
        const floats = floatView({
          floatless: entry.floatless,
          float_micro: entry.float_micro,
          float_percentile_bps: entry.float_percentile_bps,
          float_tier: entry.float_tier,
          float_badges: entry.float_badges,
        })
        const floatText = floatDisplayText({
          floatless: floats.floatless,
          float_micro: floats.float_micro,
        })
        const variantLine = isInstance
          ? [
              wearLabel(entry.wear),
              editionLabel(entry.edition),
              floatText ? `float ${floatText}` : null,
            ]
              .filter(Boolean)
              .join(' · ')
          : `${entry.qty} in stack · ${entry.category_name}`
        const pnlPositive = entry.pnl_cents > 0
        const pnlNegative = entry.pnl_cents < 0
        const cert = entry.certificate ?? null
        const stickerDisabledReason = !isInstance
          ? 'Stickers can only be applied to unique skin instances.'
          : ineligibleStickerReason
            ? ineligibleStickerReason
            : stickerLockReason
              ? `Cannot apply stickers while ${stickerLockReason.toLowerCase()}.`
              : freeSlots <= 0
                ? `All ${stickerSlots} sticker slots are already filled. Scrape an applied sticker from Overview to free a slot (destroyed with no refund).`
                : null
        const certifyDisabledReason = !isInstance
          ? 'Curator Certification applies to unique skin instances only.'
          : !entry.provenance_eligible
            ? 'Only rare, high-value instances are eligible for Pedigree and certification.'
            : cert
              ? `Already certified · ${certificateTierLabel(cert.tier)} (${shortRef(cert.id)}).`
              : null
        return {
          displayName,
          floats,
          variantLine,
          pnlPositive,
          pnlNegative,
          cert,
          stickerDisabledReason,
          certifyDisabledReason,
        }
      })()
    : null

  return {
    tab,
    setTab,
    isInstance,
    instanceId,
    isStack,
    tradable,
    lockState,
    listed,
    vaultDisabledReason,
    marketDisabledReason,
    stickerEligible,
    freeSlots,
    collateralStatus,
    isCollateral,
    retryCollateralCheck,
    stackTrades: {
      trades: stackTradesQuery.data?.items,
      loading: stackTradesQuery.isLoading,
      error: stackTradesQuery.isError ? stackTradesQuery.error : undefined,
    },
    derived,
  }
}
