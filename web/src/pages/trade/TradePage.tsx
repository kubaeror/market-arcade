import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react'
import { Link, useSearchParams } from 'react-router-dom'

import { errorMessage } from '../../api/client'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useMe } from '../../hooks/queries'
import {
  useExchangePartners,
  useToggleTradeFavorite,
  useTradeFavorites,
  useTradeItems,
} from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useToast } from '../../components/ui/ToastContext'
import { shortRef } from '../../lib/actorLabels'
import { offerStatusMeta } from '../../lib/exchange'
import { clearSelection, setSelectionStackQty, type ItemSelection } from '../../lib/items'
import { filterTradableItems } from '../../lib/tradability'
import { cardFromTradeItem, type TradeCardData } from '../../lib/trade'
import {
  activeTradeFilterCount,
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  tradeFiltersToApiParams,
  writeTradeFiltersToParams,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { Drawer } from '../../components/ui/Drawer'
import { FilterDrawer } from '../../components/ui/Filters'
import { PageShell } from '../../components/layout/PageShell'
import { TradeActiveChips } from '../../components/trade/TradeActiveChips'
import { TradeConfirmDialog } from '../../components/trade/TradeConfirmDialog'
import { TradeFilterSidebar } from '../../components/trade/TradeFilterSidebar'
import { TradeInventoryPanel } from '../../components/trade/TradeInventoryPanel'
import { TradeOfferBar } from '../../components/trade/TradeOfferBar'
import { TradePageHeader } from '../../components/trade/TradePageHeader'
import { TradeResults } from '../../components/trade/TradeResults'
import { TradeToolbar } from '../../components/trade/TradeToolbar'
import { TradeBulkBar } from '../../components/trade/TradeBulkBar'
import { TradeInspectModal } from '../../components/trade/TradeInspectModal'
import { TradeUpSuggestions } from '../../components/trade/TradeUpSuggestions'
import { activeTradeChips } from './tradeChips'
import { useTradeOffer } from './useTradeOffer'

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
  const liveNow = useWorldNow()
  const toast = useToast()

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
  const items = tradeQuery.data?.items ?? []
  const inventoryItems = useMemo(
    () => inventoryQuery.data?.items ?? [],
    [inventoryQuery.data?.items],
  )
  const tradableInventoryCount = useMemo(
    () => filterTradableItems(inventoryItems).length,
    [inventoryItems],
  )
  const worldTimeMs = tradeQuery.data?.world_time_ms ?? liveNow
  const selectedPartner =
    partners.find((partner) => partner.id === partnerId) ?? tradeQuery.data?.partner ?? null
  const partnerName = selectedPartner?.name ?? 'VAULT730 Trade Desk'

  const offer = useTradeOffer(partnerId)
  const [inventoryOpen, setInventoryOpen] = useState(false)
  const [filtersOpen, setFiltersOpen] = useState(false)
  const [bulkMode, setBulkMode] = useState(false)
  const [inspect, setInspect] = useState<{ cards: TradeCardData[]; index: number } | null>(null)
  const offerBarRef = useRef<HTMLElement>(null)
  const [offerBarHeight, setOfferBarHeight] = useState<number | null>(null)

  useEffect(() => {
    const bar = offerBarRef.current
    if (!bar) {
      return
    }
    const measure = () => {
      const height = Math.ceil(bar.getBoundingClientRect().height)
      if (height > 0) {
        setOfferBarHeight(height)
      }
    }
    measure()
    if (typeof ResizeObserver === 'undefined') {
      return
    }
    const observer = new ResizeObserver(measure)
    observer.observe(bar)
    return () => observer.disconnect()
  }, [])

  const favoritesQuery = useTradeFavorites(profileId)
  const favoriteSet = useMemo(
    () => new Set(favoritesQuery.data?.items ?? []),
    [favoritesQuery.data?.items],
  )
  const toggleFavorite = useToggleTradeFavorite(profileId)
  const handleToggleFavorite = (sku: string) => {
    const nextFavorite = !favoriteSet.has(sku)
    toggleFavorite.mutate(
      { sku, favorite: nextFavorite },
      {
        onSuccess: () => {
          toast.success(
            nextFavorite ? 'Added to Trade favorites.' : 'Removed from Trade favorites.',
            'Favorites',
          )
        },
        onError: (error) => toast.error(errorMessage(error), 'Favorites update failed'),
      },
    )
  }

  const setInspectCards = useCallback(
    (cards: TradeCardData[], index: number) => {
      setInspect({ cards, index })
    },
    [],
  )
  const inspectFromResults = (index: number) => {
    setInspect({ cards: items.map(cardFromTradeItem), index })
  }

  const selectAllVisibleSite = () => {
    const instances = [...offer.receive.instances]
    let next: ItemSelection = { instances, stacks: [...offer.receive.stacks] }
    for (const item of items) {
      if (item.locked) {
        continue
      }
      if (item.kind === 'instance') {
        const id = item.instance_id ?? ''
        if (id && !instances.includes(id)) {
          instances.push(id)
        }
      } else if ((next.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) === 0) {
        next = setSelectionStackQty(next, item.sku, 1, item.qty)
      }
    }
    offer.setReceive({ ...next, instances })
  }

  const applySuggestion = (receive: ItemSelection, profileTopupCents: number) => {
    offer.setReceive(receive)
    offer.setProfileTopup(
      profileTopupCents > 0 ? (profileTopupCents / 100).toFixed(2) : '',
    )
    offer.setAutoCover(false)
  }

  const applyBudgetSelection = (
    selection: ItemSelection,
    response: { side: string },
  ) => {
    if (response.side === 'give') {
      offer.setGive(selection)
    } else {
      offer.setReceive(selection)
    }
    offer.setProfileTopup('')
    offer.setAutoCover(false)
  }

  const copyLink = async () => {
    try {
      await navigator.clipboard.writeText(window.location.href)
      toast.success('Trade link copied.', 'Share')
    } catch {
      toast.info('Copy the URL from the address bar to share this view.', 'Share')
    }
  }

  const selectedFilterCategories = useMemo(() => {
    const fromList = filters.categories ? filters.categories.split(',').filter(Boolean) : []
    if (fromList.length > 0) {
      return fromList
    }
    return filters.category ? [filters.category] : []
  }, [filters.categories, filters.category])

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
      favorites={favoriteSet}
      onToggleFavorite={handleToggleFavorite}
      onInspect={setInspectCards}
      bulkMode={bulkMode}
    />
  )

  return (
    <PageShell
      width="wide"
      spacing="space-y-3"
      data-testid="trade-shell"
      style={
        offerBarHeight != null
          ? ({ '--trade-offer-bar-height': `${offerBarHeight}px` } as CSSProperties)
          : undefined
      }
    >
      <TradePageHeader
        inventoryCount={tradableInventoryCount}
        activeFilterCount={activeCount}
        onOpenInventory={() => setInventoryOpen(true)}
        onOpenFilters={() => setFiltersOpen(true)}
      />

      <TradeOfferBar
        barRef={offerBarRef}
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
            <span className="font-semibold">{offerStatusMeta(offer.lastOffer.status).label}</span> trade{' '}
            <span className="num text-text2" title={offer.lastOffer.id}>
              {shortRef(offer.lastOffer.id)}
            </span>{' '}
            with {partnerName}.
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
          <div className="sticky top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)] max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)] overflow-y-auto rounded-panel border border-line bg-surface p-3">
            {inventoryPanel}
          </div>
        </aside>

        <aside className="hidden lg:block" aria-label="Trade filters">
          <div className="sticky top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)] max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)] overflow-y-auto rounded-panel border border-line bg-surface p-3.5">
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
            onCopyLink={() => void copyLink()}
          />
          <TradeActiveChips
            chips={chips}
            activeCount={activeCount}
            onClear={updateFilters}
            onReset={resetFilters}
          />
          <TradeUpSuggestions
            partnerId={partnerId}
            give={offer.give}
            preview={offer.preview}
            onApply={applySuggestion}
            onCoverCounter={offer.coverCounter}
          />
          <TradeBulkBar
            partnerId={partnerId}
            categories={selectedFilterCategories}
            preview={offer.preview}
            receiveCount={offer.receiveCount}
            giveCount={offer.giveCount}
            bulkMode={bulkMode}
            onToggleBulkMode={setBulkMode}
            onSelectAllVisible={selectAllVisibleSite}
            onClear={() => {
              offer.setGive(clearSelection())
              offer.setReceive(clearSelection())
            }}
            onApplyBudgetSelection={applyBudgetSelection}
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
            favorites={favoriteSet}
            onToggleFavorite={handleToggleFavorite}
            onInspect={inspectFromResults}
            bulkMode={bulkMode}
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
      <FilterDrawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        title="Trade filters"
        subtitle="Live Trade filters synced with the URL"
        total={total}
        totalLabel="items"
        onReset={resetFilters}
      >
        {filterPanel}
      </FilterDrawer>

      <TradeInspectModal
        open={Boolean(inspect)}
        item={inspect ? (inspect.cards[inspect.index] ?? null) : null}
        items={inspect?.cards ?? []}
        index={inspect?.index ?? 0}
        onIndexChange={(nextIndex) =>
          setInspect((current) =>
            current ? { ...current, index: Math.max(0, Math.min(current.cards.length - 1, nextIndex)) } : current,
          )
        }
        onClose={() => setInspect(null)}
      />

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
    </PageShell>
  )
}
