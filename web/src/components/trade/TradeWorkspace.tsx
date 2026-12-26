import { useMemo, useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'

import type {
  InventoryItem,
  PartnerInfo,
  TradeFacets,
  TradeItemsResponse,
} from '../../api/types'
import type { TradeOfferController } from '../../hooks/useTradeOffer'
import { useWorldNow } from '../../hooks/useWorldNow'
import { offerStatusMeta } from '../../lib/exchange'
import { centsToInput } from '../../lib/format'
import { clearSelection, setSelectionStackQty, type ItemSelection } from '../../lib/items'
import { shortRef } from '../../lib/actorLabels'
import { filterTradableItems } from '../../lib/tradability'
import { isLockedForNonMarket } from '../../lib/locks'
import { cardFromTradeItem, type TradeCardData } from '../../lib/trade'
import { activeTradeChips } from '../../lib/tradeChips'
import { activeTradeFilterCount, type TradeFilters } from '../../lib/tradeFilters'
import { useToast } from '../ui/ToastContext'
import { TradeActiveChips } from './TradeActiveChips'
import { TradeBulkBar } from './TradeBulkBar'
import { TradeConfirmDialog } from './TradeConfirmDialog'
import { TradeFilterSidebar } from './TradeFilterSidebar'
import { TradeInspectModal } from './TradeInspectModal'
import { TradeInventoryPanel } from './TradeInventoryPanel'
import { TradeOfferBar } from './TradeOfferBar'
import { TradeResults } from './TradeResults'
import { TradeToolbar } from './TradeToolbar'
import { TradeUpSuggestions } from './TradeUpSuggestions'
import {
  TradeWorkspaceFrame,
  type TradeWorkspaceHeaderControls,
} from './TradeWorkspaceFrame'

export type { TradeWorkspaceHeaderControls }

export interface TradeWorkspaceInventoryQuery {
  data?: { items: InventoryItem[] }
  isLoading: boolean
  isError: boolean
  error?: unknown
  refetch: () => unknown
}

export interface TradeWorkspaceTradeQuery {
  data?: TradeItemsResponse
  isLoading: boolean
  isError: boolean
  isFetching: boolean
  error?: unknown
  refetch: () => unknown
}

export interface TradeWorkspaceProps {
  profileId: string
  vaultBalanceCents: number
  filters: TradeFilters
  onChangeFilters: (patch: Partial<TradeFilters>) => void
  onResetFilters: () => void
  partnerId: string
  partners: PartnerInfo[]
  selectedPartner: PartnerInfo | null
  partnersError: unknown
  onRetryPartners: () => void
  onPartnerChange: (id: string) => void
  tradeQuery: TradeWorkspaceTradeQuery
  inventoryQuery: TradeWorkspaceInventoryQuery
  favorites: Set<string>
  onToggleFavorite: (sku: string) => void
  offer: TradeOfferController
  renderHeader?: (controls: TradeWorkspaceHeaderControls) => ReactNode
  showMessage?: boolean
  offerBarSubmitLabel?: string
  confirmTitle?: string
  confirmDescription?: string
  confirmLabel?: string
  confirmDecision?: string | null
  showDeclineWarning?: boolean
}

/** Shared CS.MONEY trade workspace used by `/trade` and `/exchange?tab=trade`. */
export function TradeWorkspace({
  profileId,
  vaultBalanceCents,
  filters,
  onChangeFilters,
  onResetFilters,
  partnerId,
  partners,
  selectedPartner,
  partnersError,
  onRetryPartners,
  onPartnerChange,
  tradeQuery,
  inventoryQuery,
  favorites,
  onToggleFavorite,
  offer,
  renderHeader,
  showMessage = false,
  offerBarSubmitLabel = 'Trade',
  confirmTitle,
  confirmDescription,
  confirmLabel,
  confirmDecision,
  showDeclineWarning = false,
}: TradeWorkspaceProps) {
  const toast = useToast()
  const liveNow = useWorldNow()
  const [bulkMode, setBulkMode] = useState(false)
  const [inspect, setInspect] = useState<{ cards: TradeCardData[]; index: number } | null>(null)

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
  const partnerName =
    selectedPartner?.name ?? tradeQuery.data?.partner?.name ?? 'VAULT730 Trade Desk'

  const setInspectCards = (cards: TradeCardData[], index: number) => {
    setInspect({ cards, index })
  }
  const inspectFromResults = (index: number) => {
    setInspect({ cards: items.map(cardFromTradeItem), index })
  }

  const selectAllVisibleSite = () => {
    const instances = [...offer.receive.instances]
    let next: ItemSelection = { instances, stacks: [...offer.receive.stacks] }
    for (const item of items) {
      if (isLockedForNonMarket(item, worldTimeMs)) {
        continue
      }
      if (item.kind === 'instance') {
        const id = item.instance_id ?? ''
        if (id && !instances.includes(id)) {
          instances.push(id)
        }
      } else if ((next.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) !== item.qty) {
        next = setSelectionStackQty(next, item.sku, item.qty, item.qty)
      }
    }
    offer.setReceive({ ...next, instances })
  }

  const applySuggestion = (receive: ItemSelection, profileTopupCents: number) => {
    offer.setReceive(receive)
    offer.setProfileTopup(profileTopupCents > 0 ? centsToInput(profileTopupCents) : '')
    offer.setAutoCover(false)
  }

  const applyBudgetSelection = (selection: ItemSelection, response: { side: string }) => {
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
  const page = tradeQuery.data?.page ?? filters.page
  const totalPages = tradeQuery.data?.total_pages ?? 1
  const total = tradeQuery.data?.total ?? 0
  const facets: TradeFacets | undefined = tradeQuery.data?.facets

  return (
    <TradeWorkspaceFrame
      inventoryCount={tradableInventoryCount}
      activeFilterCount={activeCount}
      renderHeader={renderHeader}
      onResetFilters={onResetFilters}
      filterDrawerTotal={total}
      filterDrawerTotalLabel="items"
      offerBar={(barRef) => (
        <TradeOfferBar
          barRef={barRef}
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
          partnerVaultBalanceCents={selectedPartner?.vault_balance_cents ?? null}
          submitLabel={offerBarSubmitLabel}
          message={showMessage ? offer.message : undefined}
          onMessageChange={showMessage ? offer.setMessage : undefined}
        />
      )}
      banner={
        offer.lastOffer && (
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
        )
      }
      inventoryPanel={
        <TradeInventoryPanel
          items={inventoryItems}
          selection={offer.give}
          onChange={offer.setGive}
          worldTimeMs={worldTimeMs}
          loading={inventoryQuery.isLoading}
          error={inventoryQuery.isError ? inventoryQuery.error : undefined}
          onRetry={() => void inventoryQuery.refetch()}
          favorites={favorites}
          onToggleFavorite={onToggleFavorite}
          onInspect={setInspectCards}
          bulkMode={bulkMode}
        />
      }
      filterPanel={
        <TradeFilterSidebar
          filters={filters}
          facets={facets}
          profileId={profileId}
          vaultBalanceCents={vaultBalanceCents}
          onChange={onChangeFilters}
          onReset={onResetFilters}
        />
      }
      toolbar={
        <TradeToolbar
          partners={partners}
          partnerId={partnerId}
          selectedPartner={selectedPartner}
          total={total}
          filters={filters}
          partnersError={partnersError}
          onRetryPartners={onRetryPartners}
          onPartnerChange={onPartnerChange}
          onFilterChange={onChangeFilters}
          onCopyLink={() => void copyLink()}
        />
      }
      chips={
        <TradeActiveChips
          chips={chips}
          activeCount={activeCount}
          onClear={onChangeFilters}
          onReset={onResetFilters}
        />
      }
      extra={
        <>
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
        </>
      }
      results={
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
          onPage={(next) => onChangeFilters({ page: next })}
          onResetFilters={onResetFilters}
          favorites={favorites}
          onToggleFavorite={onToggleFavorite}
          onInspect={inspectFromResults}
          bulkMode={bulkMode}
        />
      }
      overlays={
        <>
          <TradeInspectModal
            open={Boolean(inspect)}
            item={inspect ? (inspect.cards[inspect.index] ?? null) : null}
            items={inspect?.cards ?? []}
            index={inspect?.index ?? 0}
            worldTimeMs={worldTimeMs}
            onIndexChange={(nextIndex) =>
              setInspect((current) =>
                current
                  ? {
                      ...current,
                      index: Math.max(0, Math.min(current.cards.length - 1, nextIndex)),
                    }
                  : current,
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
            title={confirmTitle}
            description={confirmDescription}
            confirmLabel={confirmLabel}
            decision={confirmDecision}
            declineWarning={showDeclineWarning && offer.preview?.decision === 'decline'}
            message={showMessage ? offer.message : undefined}
          />
        </>
      }
    />
  )
}
