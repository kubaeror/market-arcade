import { useCallback, useEffect, useMemo, useRef } from 'react'
import { useSearchParams } from 'react-router-dom'

import { useInventoryList } from '../../hooks/inventoryQueries'
import { useMe } from '../../hooks/queries'
import { useTradeFavoritesController } from '../../hooks/useTradeFavorites'
import { useTradeOffer } from '../../hooks/useTradeOffer'
import { useExchangePartners, useTradeItems } from '../../hooks/venueQueries'
import {
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  tradeFiltersToApiParams,
  writeTradeFiltersToParams,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { PageShell } from '../../components/layout/PageShell'
import { TradePageHeader } from '../../components/trade/TradePageHeader'
import { TradeWorkspace } from '../../components/trade/TradeWorkspace'

export function TradePage() {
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
  const me = useMe().data
  const profileId = me?.id ?? ''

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

  const partnersQuery = useExchangePartners()
  const partners = useMemo(() => partnersQuery.data?.items ?? [], [partnersQuery.data?.items])
  const requestedPartner = searchParams.get('partner')?.trim() || 'trade_desk'
  const matchedPartner = partners.find(
    (partner) => partner.id === requestedPartner && partner.unlocked,
  )
  const fallbackPartner =
    partners.find((partner) => partner.id === 'trade_desk' && partner.unlocked) ??
    partners.find((partner) => partner.unlocked)
  const partnerId = matchedPartner?.id ?? fallbackPartner?.id ?? requestedPartner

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
  const tradeQuery = useTradeItems(apiParams)
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const selectedPartner =
    partners.find((partner) => partner.id === partnerId) ?? tradeQuery.data?.partner ?? null

  const offer = useTradeOffer(partnerId)
  const { favoriteSet, handleToggleFavorite } = useTradeFavoritesController(profileId)
  const vaultBalanceCents = me?.balances.vault_cents ?? 0

  return (
    <PageShell width="wide" spacing="space-y-3">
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
        renderHeader={({ inventoryCount, activeFilterCount, onOpenInventory, onOpenFilters }) => (
          <TradePageHeader
            inventoryCount={inventoryCount}
            activeFilterCount={activeFilterCount}
            onOpenInventory={onOpenInventory}
            onOpenFilters={onOpenFilters}
          />
        )}
      />
    </PageShell>
  )
}
