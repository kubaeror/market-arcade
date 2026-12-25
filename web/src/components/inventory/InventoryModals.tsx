import { Suspense } from 'react'

import type {
  Category,
  InventoryItem,
  InventoryLockerSummary,
  InventoryResponse,
  StickerScrapeResultResponse,
} from '../../api/types'
import { lazyNamed } from '../../lib/lazyNamed'
import { uniqueEscrowOrderIds } from '../../lib/inventory'
import type { InventoryViewFilters } from '../../lib/inventoryFilters'
import type { SellCandidate } from '../../lib/sell'
import type { MarketLinkEntry } from './BulkMarketLinksModal'
import type { MoveSourceItem } from './MoveToLockerModal'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { pluralize } from '../../lib/format'

const InventoryFilterDrawer = lazyNamed<{
  open: boolean
  onClose: () => void
  filters: InventoryViewFilters
  categories: Category[]
  onChange: (patch: Partial<InventoryViewFilters>) => void
}>(() => import('./InventoryFilterDrawer'), 'InventoryFilterDrawer')
const InstanceDetailDrawer = lazyNamed<{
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
}>(() => import('./InstanceDetailDrawer'), 'InstanceDetailDrawer')
const SellToVaultModal = lazyNamed<{
  open: boolean
  onClose: () => void
  candidates: SellCandidate[]
  initialSelection: Array<{ key: string; qty?: number }>
  worldTimeMs?: number
}>(() => import('../vault/SellToVaultModal'), 'SellToVaultModal')
const MoveToLockerModal = lazyNamed<{
  open: boolean
  onClose: () => void
  sources: MoveSourceItem[]
  lockers: InventoryLockerSummary[]
}>(() => import('./MoveToLockerModal'), 'MoveToLockerModal')
const StickerCraftModal = lazyNamed<{
  open: boolean
  onClose: () => void
  instance: InventoryItem | null
}>(() => import('./StickerCraftModal'), 'StickerCraftModal')
const CuratorCertifyModal = lazyNamed<{
  open: boolean
  onClose: () => void
  instance: InventoryItem | null
}>(() => import('./CuratorCertifyModal'), 'CuratorCertifyModal')
const AutoFileRulesPanel = lazyNamed<{
  open: boolean
  onClose: () => void
  categories: Category[]
  lockers: InventoryLockerSummary[]
  inventoryItems: InventoryItem[]
}>(() => import('./AutoFileRulesPanel'), 'AutoFileRulesPanel')
const BulkMarketLinksModal = lazyNamed<{
  open: boolean
  onClose: () => void
  entries: MarketLinkEntry[]
  title?: string
  description?: string
}>(() => import('./BulkMarketLinksModal'), 'BulkMarketLinksModal')

export interface InventoryModalsProps {
  filtersOpen: boolean
  onCloseFilters: () => void
  filters: InventoryViewFilters
  categories: Category[]
  onFiltersChange: (patch: Partial<InventoryViewFilters>) => void
  detailEntry: InventoryItem | null
  onCloseDetail: () => void
  lockers: NonNullable<InventoryResponse['lockers']>
  worldTimeMs: number
  onSellFromDrawer: (entry: InventoryItem) => void
  onMoveFromDrawer: (entry: InventoryItem) => void
  onStickerFromDrawer: (entry: InventoryItem) => void
  onCertifyFromDrawer: (entry: InventoryItem) => void
  onStickerScraped: (result: StickerScrapeResultResponse) => void
  sellOpen: boolean
  onCloseSell: () => void
  sellCandidates: SellCandidate[]
  sellInitial: Array<{ key: string; qty?: number }>
  moveOpen: boolean
  onCloseMove: () => void
  moveSources: MoveSourceItem[]
  stickerOpen: boolean
  onCloseSticker: () => void
  stickerEntry: InventoryItem | null
  certifyOpen: boolean
  onCloseCertify: () => void
  certifyEntry: InventoryItem | null
  rulesOpen: boolean
  onCloseRules: () => void
  items: InventoryItem[]
  bulkLinksOpen: boolean
  onCloseBulkLinks: () => void
  bulkLinks: { entries: MarketLinkEntry[]; title: string; description?: string }
  cancelOpen: boolean
  onCloseCancel: () => void
  onConfirmCancelOrders: () => void
  cancelEntries: InventoryItem[]
  cancelling: boolean
}

/** Inventory drawers, craft/certify modals and confirmation dialogs. */
export function InventoryModals({
  filtersOpen,
  onCloseFilters,
  filters,
  categories,
  onFiltersChange,
  detailEntry,
  onCloseDetail,
  lockers,
  worldTimeMs,
  onSellFromDrawer,
  onMoveFromDrawer,
  onStickerFromDrawer,
  onCertifyFromDrawer,
  onStickerScraped,
  sellOpen,
  onCloseSell,
  sellCandidates,
  sellInitial,
  moveOpen,
  onCloseMove,
  moveSources,
  stickerOpen,
  onCloseSticker,
  stickerEntry,
  certifyOpen,
  onCloseCertify,
  certifyEntry,
  rulesOpen,
  onCloseRules,
  items,
  bulkLinksOpen,
  onCloseBulkLinks,
  bulkLinks,
  cancelOpen,
  onCloseCancel,
  onConfirmCancelOrders,
  cancelEntries,
  cancelling,
}: InventoryModalsProps) {
  return (
    <>
      {filtersOpen && (
        <Suspense fallback={null}>
          <InventoryFilterDrawer
            open
            onClose={() => onCloseFilters()}
            filters={filters}
            categories={categories}
            onChange={onFiltersChange}
          />
        </Suspense>
      )}

      {detailEntry != null && (
        <Suspense fallback={null}>
          <InstanceDetailDrawer
            open
            entry={detailEntry}
            lockers={lockers.map((locker) => ({ id: locker.id, name: locker.name }))}
            worldTimeMs={worldTimeMs}
            onClose={() => onCloseDetail()}
            onSell={onSellFromDrawer}
            onMove={onMoveFromDrawer}
            onApplySticker={onStickerFromDrawer}
            onCertify={onCertifyFromDrawer}
            onStickerScraped={onStickerScraped}
          />
        </Suspense>
      )}

      {sellOpen && (
        <Suspense fallback={null}>
          <SellToVaultModal
            open
            onClose={() => onCloseSell()}
            candidates={sellCandidates}
            initialSelection={sellInitial}
            worldTimeMs={worldTimeMs}
          />
        </Suspense>
      )}

      {moveOpen && (
        <Suspense fallback={null}>
          <MoveToLockerModal
            open
            onClose={() => onCloseMove()}
            sources={moveSources}
            lockers={lockers}
          />
        </Suspense>
      )}

      {stickerOpen && (
        <Suspense fallback={null}>
          <StickerCraftModal
            open
            onClose={() => onCloseSticker()}
            instance={stickerEntry}
          />
        </Suspense>
      )}

      {certifyOpen && (
        <Suspense fallback={null}>
          <CuratorCertifyModal
            open
            onClose={() => onCloseCertify()}
            instance={certifyEntry}
          />
        </Suspense>
      )}

      {rulesOpen && (
        <Suspense fallback={null}>
          <AutoFileRulesPanel
            open
            onClose={() => onCloseRules()}
            categories={categories}
            lockers={lockers}
            inventoryItems={items}
          />
        </Suspense>
      )}

      {bulkLinksOpen && (
        <Suspense fallback={null}>
          <BulkMarketLinksModal
            open
            onClose={() => onCloseBulkLinks()}
            entries={bulkLinks.entries}
            title={bulkLinks.title}
            description={bulkLinks.description}
          />
        </Suspense>
      )}

      <ConfirmDialog
        open={cancelOpen}
        onClose={() => onCloseCancel()}
        onConfirm={() => onConfirmCancelOrders()}
        title="Cancel open orders?"
        description={`Cancel ${pluralize(uniqueEscrowOrderIds(cancelEntries).length, 'order')} and release their escrowed cash/items. Any remaining unfilled quantity returns to your inventory.`}
        confirmLabel="Cancel orders"
        variant="danger"
        loading={cancelling}
      />
    </>
  )
}
