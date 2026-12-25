import { useCallback, useEffect, useMemo, useRef } from 'react'
import { useSearchParams } from 'react-router-dom'

import type { ExchangeOffer } from '../../api/types'
import { statusToast } from '../../lib/exchangeOfferForm'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useTradeFavoritesController } from '../../hooks/useTradeFavorites'
import { useTradeOffer } from '../../hooks/useTradeOffer'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useExchangePartners, useTradeItems } from '../../hooks/venueQueries'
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

  useResetOnChange(draft, () => {
    if (!draft) {
      return
    }
    const existing = draft.offer
    const mine = existing.profile_id === profileId
    offer.setCounterId(draft.counterId)
    offer.setGive({
      instances: mine ? existing.profile_gives_instances : existing.profile_receives_instances,
      stacks: mine ? existing.profile_gives_stacks : existing.profile_receives_stacks,
    })
    offer.setReceive({
      instances: mine ? existing.profile_receives_instances : existing.profile_gives_instances,
      stacks: mine ? existing.profile_receives_stacks : existing.profile_gives_stacks,
    })
    offer.setProfileTopup(
      existing.profile_topup_cents > 0 ? (existing.profile_topup_cents / 100).toFixed(2) : '',
    )
    offer.setPartnerTopup(
      existing.partner_topup_cents > 0 ? (existing.partner_topup_cents / 100).toFixed(2) : '',
    )
    offer.setAutoCover(false)
    offer.setMessage(existing.message ?? '')
    offer.setSubmitError(null)
    offer.setConfirmOpen(false)
    offer.setLastOffer(null)
  })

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
    onDraftConsumed()
  }, [draft, draftPartnerId, currentPartnerParam, applyParams, onDraftConsumed])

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
