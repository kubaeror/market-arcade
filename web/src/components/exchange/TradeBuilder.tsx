import { useCallback, useEffect, useMemo, useRef } from 'react'
import { useSearchParams } from 'react-router-dom'

import type { ExchangeOffer, InventoryItem } from '../../api/types'
import { statusToast } from '../../lib/exchangeOfferForm'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useTradeFavoritesController } from '../../hooks/useTradeFavorites'
import { useTradeOffer } from '../../hooks/useTradeOffer'
import { useExchangePartners, useTradeItems } from '../../hooks/venueQueries'
import { isAvailableForNonMarket } from '../../lib/locks'
import { filterTradableItems } from '../../lib/tradability'
import { centsToInput } from '../../lib/format'
import {
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  tradeFiltersToApiParams,
  writeTradeFiltersToParams,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { ShopTradeWorkspace } from '../trade/ShopTradeWorkspace'
import { TradeWorkspace } from '../trade/TradeWorkspace'

export interface ExchangeDraft {
  offer: ExchangeOffer
  counterId: string
}

export interface TradeBuilderProps {
  profileId: string
  vaultBalanceCents: number
  draft: ExchangeDraft | null
  initialPartnerId?: string
  onDraftConsumed: () => void
  onCreated: (offer: ExchangeOffer) => void
}

function sanitizeGiveSelection(
  selection: { instances: string[]; stacks: Array<{ sku: string; qty: number }> },
  inventory: InventoryItem[],
  nowMs: number,
): { instances: string[]; stacks: Array<{ sku: string; qty: number }> } {
  const available = filterTradableItems(inventory).filter((item) =>
    isAvailableForNonMarket(item, nowMs),
  )
  const instanceIds = new Set(
    available
      .filter((item) => item.kind === 'instance')
      .map((item) => item.instance_id ?? item.id),
  )
  const stackQty = new Map<string, number>()
  for (const item of available) {
    if (item.kind === 'stack') {
      stackQty.set(item.sku, (stackQty.get(item.sku) ?? 0) + Math.max(0, item.qty))
    }
  }
  return {
    instances: [...new Set(selection.instances.filter((id) => instanceIds.has(id)))],
    stacks: selection.stacks
      .map((line) => ({
        sku: line.sku,
        qty: Math.floor(Math.min(Math.max(0, line.qty), stackQty.get(line.sku) ?? 0)),
      }))
      .filter((line) => line.qty > 0),
  }
}

/**
 * `/exchange?tab=trade` CS.MONEY trade workspace. Shares layout, cards,
 * filters, partners, favorites, offer bar and inspect/confirm UX with `/trade`
 * while preserving Exchange counter drafts, messages and legacy offer rules.
 */
export function TradeBuilder({
  profileId,
  vaultBalanceCents,
  draft,
  initialPartnerId,
  onDraftConsumed,
  onCreated,
}: TradeBuilderProps) {
  const [searchParams, setSearchParams] = useSearchParams()
  const latestParamsRef = useRef<URLSearchParams>(new URLSearchParams(searchParams))
  useEffect(() => {
    latestParamsRef.current = searchParams
  }, [searchParams])
  const applyParams = useCallback(
    (mutate: (prev: URLSearchParams) => URLSearchParams) => {
      const next = mutate(new URLSearchParams(latestParamsRef.current))
      latestParamsRef.current = next
      setSearchParams(next, { replace: true })
    },
    [setSearchParams],
  )

  const filters = useMemo(() => parseTradeFilters(searchParams), [searchParams])
  const updateFilters = useCallback(
    (patch: Partial<TradeFilters>) => {
      applyParams((prev) => {
        const current = parseTradeFilters(prev)
        return writeTradeFiltersToParams(prev, { ...current, ...patch })
      })
    },
    [applyParams],
  )
  const resetFilters = useCallback(() => {
    applyParams((prev) => writeTradeFiltersToParams(prev, DEFAULT_TRADE_FILTERS))
  }, [applyParams])

  const draftPartnerId = useMemo(() => {
    if (!draft) {
      return null
    }
    const mine = draft.offer.profile_id === profileId
    return mine ? draft.offer.partner_id : `profile_${draft.offer.profile_id}`
  }, [draft, profileId])

  const partnersQuery = useExchangePartners()
  const partners = useMemo(() => partnersQuery.data?.items ?? [], [partnersQuery.data?.items])
  const requestedPartner =
    draftPartnerId ??
    (searchParams.get('partner')?.trim() || initialPartnerId || 'trade_desk')
  const shopMode = !draft && requestedPartner === 'shop'
  const matchedPartner = partners.find(
    (partner) => partner.id === requestedPartner && partner.unlocked,
  )
  const fallbackPartner =
    partners.find((partner) => partner.id === 'trade_desk' && partner.unlocked) ??
    partners.find((partner) => partner.unlocked)
  const partnerId = shopMode
    ? 'shop'
    : (matchedPartner?.id ?? fallbackPartner?.id ?? requestedPartner)

  const handlePartnerChange = (nextId: string) => {
    applyParams((prev) => {
      const params = new URLSearchParams(prev)
      if (nextId === 'trade_desk') {
        params.delete('partner')
      } else {
        params.set('partner', nextId)
      }
      return params
    })
  }

  const apiParams = useMemo(
    () => tradeFiltersToApiParams(filters, partnerId),
    [filters, partnerId],
  )
  const tradeQuery = useTradeItems(apiParams, !shopMode)
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const selectedPartner =
    partners.find((partner) => partner.id === partnerId) ?? tradeQuery.data?.partner ?? null

  const offer = useTradeOffer(partnerId, {
    allowDeclineSubmit: true,
    errorTitle: 'Offer not sent',
    noticeForStatus: statusToast,
    onCreated,
  })
  const { favoriteSet, handleToggleFavorite } = useTradeFavoritesController(profileId)

  const draftAppliedKeyRef = useRef<string | null>(null)
  const draftKey = draft ? `${draft.counterId}:${draft.offer.id}` : ''

  useEffect(() => {
    if (!draft) {
      draftAppliedKeyRef.current = null
      return
    }
    if (!inventoryQuery.data) {
      return
    }
    if (draftAppliedKeyRef.current === draftKey) {
      return
    }
    draftAppliedKeyRef.current = draftKey
    const existing = draft.offer
    const mine = existing.profile_id === profileId
    const rawGive = mine
      ? {
          instances: existing.profile_gives_instances,
          stacks: existing.profile_gives_stacks,
        }
      : {
          instances: existing.profile_receives_instances,
          stacks: existing.profile_receives_stacks,
        }
    const receive = mine
      ? {
          instances: existing.profile_receives_instances,
          stacks: existing.profile_receives_stacks,
        }
      : {
          instances: existing.profile_gives_instances,
          stacks: existing.profile_gives_stacks,
        }
    const nowMs =
      tradeQuery.data?.world_time_ms ?? inventoryQuery.data.world_time_ms ?? 0
    offer.setCounterId(draft.counterId)
    offer.setGive(sanitizeGiveSelection(rawGive, inventoryQuery.data.items ?? [], nowMs))
    offer.setReceive(receive)
    offer.setProfileTopup(
      existing.profile_topup_cents > 0 ? centsToInput(existing.profile_topup_cents) : '',
    )
    offer.setPartnerTopup(
      existing.partner_topup_cents > 0 ? centsToInput(existing.partner_topup_cents) : '',
    )
    offer.setAutoCover(false)
    offer.setMessage(existing.message ?? '')
    offer.setSubmitError(null)
    offer.setConfirmOpen(false)
    offer.setLastOffer(null)
  }, [draft, draftKey, inventoryQuery.data, offer, profileId, tradeQuery.data?.world_time_ms])

  const currentPartnerParam = searchParams.get('partner')?.trim() ?? ''
  useEffect(() => {
    if (!draft || !draftPartnerId) {
      return
    }
    const targetParam = draftPartnerId === 'trade_desk' ? '' : draftPartnerId
    if (currentPartnerParam !== targetParam) {
      applyParams((prev) => {
        const params = new URLSearchParams(prev)
        if (targetParam) {
          params.set('partner', targetParam)
        } else {
          params.delete('partner')
        }
        return params
      })
      return
    }
    if (!inventoryQuery.data || draftAppliedKeyRef.current !== draftKey) {
      return
    }
    onDraftConsumed()
  }, [
    draft,
    draftKey,
    draftPartnerId,
    currentPartnerParam,
    applyParams,
    inventoryQuery.data,
    onDraftConsumed,
  ])

  const partnerName =
    selectedPartner?.name ?? tradeQuery.data?.partner?.name ?? 'VAULT730 Trade Desk'

  const proposerDecision =
    offer.preview && offer.counterId === null && offer.preview.partner.kind === 'profile'
      ? 'manual'
      : (offer.preview?.decision ?? null)

  if (shopMode) {
    return (
      <ShopTradeWorkspace
        profileId={profileId}
        vaultBalanceCents={vaultBalanceCents}
        partners={partners}
        partnersError={partnersQuery.isError ? partnersQuery.error : null}
        onRetryPartners={() => void partnersQuery.refetch()}
        onPartnerChange={handlePartnerChange}
        favorites={favoriteSet}
        onToggleFavorite={handleToggleFavorite}
      />
    )
  }

  return (
    <TradeWorkspace
      profileId={profileId}
      vaultBalanceCents={vaultBalanceCents}
      filters={filters}
      onChangeFilters={updateFilters}
      onResetFilters={resetFilters}
      partnerId={partnerId}
      partners={partners}
      selectedPartner={selectedPartner}
      partnersError={partnersQuery.isError ? partnersQuery.error : null}
      onRetryPartners={() => void partnersQuery.refetch()}
      onPartnerChange={handlePartnerChange}
      tradeQuery={tradeQuery}
      inventoryQuery={inventoryQuery}
      favorites={favoriteSet}
      onToggleFavorite={handleToggleFavorite}
      offer={offer}
      showMessage
      offerBarSubmitLabel={offer.counterId ? 'Send counter offer' : 'Request trade'}
      confirmTitle={
        offer.counterId ? 'Send counter offer?' : `Request trade with ${partnerName}?`
      }
      confirmDescription="This action is final once accepted by the partner."
      confirmLabel={offer.counterId ? 'Send counter offer' : 'Request trade'}
      confirmDecision={proposerDecision}
      showDeclineWarning={offer.counterId === null && selectedPartner?.kind !== 'profile'}
    />
  )
}
