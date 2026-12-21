import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'

import { useInventoryList } from '../../hooks/inventoryQueries'
import { useMe } from '../../hooks/queries'
import { useExchangePartners, useTradeItems } from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import {
  activeTradeFilterCount,
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  tradeFiltersToApiParams,
  writeTradeFiltersToParams,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { Drawer } from '../../components/ui/Drawer'
import { TradeActiveChips } from '../../components/trade/TradeActiveChips'
import { TradeConfirmDialog } from '../../components/trade/TradeConfirmDialog'
import { TradeFilterSidebar } from '../../components/trade/TradeFilterSidebar'
import { TradeInventoryPanel } from '../../components/trade/TradeInventoryPanel'
import { TradeOfferBar } from '../../components/trade/TradeOfferBar'
import { TradePageHeader } from '../../components/trade/TradePageHeader'
import { TradeResults } from '../../components/trade/TradeResults'
import { TradeToolbar } from '../../components/trade/TradeToolbar'
import { activeTradeChips } from './tradeChips'
import { useTradeOffer } from './useTradeOffer'

export function TradePage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const latestParamsRef = useRef<URLSearchParams>(new URLSearchParams(searchParams))
  latestParamsRef.current = searchParams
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
  const liveNow = useWorldNow()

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
  const [partnerId, setPartnerId] = useState(requestedPartner)

  useEffect(() => {
    if (partners.length === 0) {
      return
    }
    const requested = searchParams.get('partner')?.trim() || 'trade_desk'
    const match = partners.find((partner) => partner.id === requested && partner.unlocked)
    if (match) {
      if (partnerId !== match.id) {
        setPartnerId(match.id)
      }
      return
    }
    const fallback =
      partners.find((partner) => partner.id === 'trade_desk' && partner.unlocked) ??
      partners.find((partner) => partner.unlocked)
    if (fallback && partnerId !== fallback.id) {
      setPartnerId(fallback.id)
    }
  }, [partners, searchParams, partnerId])

  const handlePartnerChange = (nextId: string) => {
    setPartnerId(nextId)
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
  const items = tradeQuery.data?.items ?? []
  const inventoryItems = inventoryQuery.data?.items ?? []
  const worldTimeMs = tradeQuery.data?.world_time_ms ?? liveNow
  const selectedPartner =
    partners.find((partner) => partner.id === partnerId) ?? tradeQuery.data?.partner ?? null
  const partnerName = selectedPartner?.name ?? 'VAULT730 Trade Desk'

  const offer = useTradeOffer(partnerId)
  const [inventoryOpen, setInventoryOpen] = useState(false)
  const [filtersOpen, setFiltersOpen] = useState(false)

  const chips = activeTradeChips(filters)
  const activeCount = activeTradeFilterCount(filters)
  const vaultBalanceCents = me?.balances.vault_cents ?? 0
  const page = tradeQuery.data?.page ?? filters.page
  const totalPages = tradeQuery.data?.total_pages ?? 1
  const total = tradeQuery.data?.total ?? 0

  const filterPanel = (
    <TradeFilterSidebar
      filters={filters}
      facets={tradeQuery.data?.facets}
      profileId={profileId}
      vaultBalanceCents={vaultBalanceCents}
      onChange={updateFilters}
      onReset={resetFilters}
    />
  )
  const inventoryPanel = (
    <TradeInventoryPanel
      items={inventoryItems}
      selection={offer.give}
      onChange={offer.setGive}
      worldTimeMs={worldTimeMs}
      loading={inventoryQuery.isLoading}
      error={inventoryQuery.isError ? inventoryQuery.error : undefined}
      onRetry={() => void inventoryQuery.refetch()}
    />
  )

  return (
    <div className="mx-auto max-w-[1780px] space-y-3 px-3 py-3 lg:px-4">
      <TradePageHeader
        inventoryCount={inventoryItems.length}
        activeFilterCount={activeCount}
        onOpenInventory={() => setInventoryOpen(true)}
        onOpenFilters={() => setFiltersOpen(true)}
      />

      <TradeOfferBar
        vaultBalanceCents={vaultBalanceCents}
        hasTerms={offer.hasTerms}
        giveCount={offer.giveCount}
        receiveCount={offer.receiveCount}
        profileTopup={offer.profileTopup}
        partnerTopup={offer.partnerTopup}
        onProfileTopupChange={offer.setProfileTopup}
        onPartnerTopupChange={offer.setPartnerTopup}
        profileTopupError={offer.profileTopupParsed.error}
        partnerTopupError={offer.partnerTopupParsed.error}
        preview={offer.preview}
        previewLoading={offer.previewLoading}
        previewError={offer.previewError}
        onRetryPreview={offer.retryPreview}
        autoCover={offer.autoCover}
        onToggleAutoCover={offer.setAutoCover}
        onCoverCounter={offer.coverCounter}
        onClear={offer.clearOffer}
        canSubmit={offer.canSubmit}
        isPending={offer.mutation.isPending}
        onSubmit={() => {
          offer.setSubmitError(null)
          offer.setConfirmOpen(true)
        }}
        partnerName={partnerName}
      />

      {offer.lastOffer && (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-2 rounded-panel border border-mint/30 bg-mint/8 px-3 py-2 text-xs text-text"
        >
          <span>
            <span className="font-semibold capitalize">{offer.lastOffer.status}</span> trade{' '}
            <span className="num text-text2">{offer.lastOffer.id}</span> with {partnerName}.
          </span>
          <span className="flex items-center gap-3">
            <Link to="/exchange?tab=offers" className="font-semibold text-mint hover:underline">
              View offers
            </Link>
            <Link to="/exchange?tab=history" className="font-semibold text-lavender hover:underline">
              History
            </Link>
          </span>
        </div>
      )}

      <div className="grid gap-3 lg:grid-cols-[248px_minmax(0,1fr)] xl:grid-cols-[260px_248px_minmax(0,1fr)]">
        <aside className="hidden xl:block" aria-label="Your inventory">
          <div className="sticky top-[168px] max-h-[calc(100vh-180px)] overflow-y-auto rounded-panel border border-line bg-surface p-3">
            {inventoryPanel}
          </div>
        </aside>

        <aside className="hidden lg:block" aria-label="Trade filters">
          <div className="sticky top-[168px] max-h-[calc(100vh-180px)] overflow-y-auto rounded-panel border border-line bg-surface p-3">
            {filterPanel}
          </div>
        </aside>

        <div className="min-w-0 space-y-2.5">
          <TradeToolbar
            partners={partners}
            partnerId={partnerId}
            selectedPartner={selectedPartner}
            total={total}
            filters={filters}
            partnersError={partnersQuery.isError ? partnersQuery.error : null}
            onRetryPartners={() => void partnersQuery.refetch()}
            onPartnerChange={handlePartnerChange}
            onFilterChange={updateFilters}
          />
          <TradeActiveChips
            chips={chips}
            activeCount={activeCount}
            onClear={updateFilters}
            onReset={resetFilters}
          />
          <TradeResults
            items={items}
            receive={offer.receive}
            setReceive={offer.setReceive}
            worldTimeMs={worldTimeMs}
            onToggleItem={offer.toggleSiteItem}
            loading={tradeQuery.isLoading}
            error={tradeQuery.isError ? tradeQuery.error : null}
            hasData={Boolean(tradeQuery.data)}
            isFetching={tradeQuery.isFetching}
            onRetry={() => void tradeQuery.refetch()}
            total={total}
            page={page}
            totalPages={totalPages}
            onPage={(next) => updateFilters({ page: next })}
            onResetFilters={resetFilters}
          />
        </div>
      </div>

      <Drawer
        open={inventoryOpen}
        onClose={() => setInventoryOpen(false)}
        side="left"
        width="sm"
        title="Your inventory"
      >
        {inventoryPanel}
      </Drawer>
      <Drawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        side="right"
        width="sm"
        title="Trade filters"
      >
        {filterPanel}
      </Drawer>

      <TradeConfirmDialog
        open={offer.confirmOpen}
        partnerName={partnerName}
        preview={offer.preview}
        submitError={offer.submitError}
        loading={offer.mutation.isPending}
        canSubmit={offer.canSubmit}
        onClose={() => offer.setConfirmOpen(false)}
        onConfirm={() => {
          if (offer.requestBody) {
            offer.setSubmitError(null)
            offer.mutation.mutate(offer.requestBody)
          }
        }}
      />
    </div>
  )
}
