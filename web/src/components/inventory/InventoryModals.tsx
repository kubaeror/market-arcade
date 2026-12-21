import type { Category, InventoryItem, InventoryResponse } from '../../api/types'
import { uniqueEscrowOrderIds } from '../../lib/inventory'
import { AutoFileRulesPanel } from './AutoFileRulesPanel'
import { BulkMarketLinksModal, type MarketLinkEntry } from './BulkMarketLinksModal'
import { CuratorCertifyModal } from './CuratorCertifyModal'
import { InstanceDetailDrawer } from './InstanceDetailDrawer'
import { InventoryFilterDrawer } from './InventoryFilterDrawer'
import { MoveToLockerModal, type MoveSourceItem } from './MoveToLockerModal'
import { StickerCraftModal } from './StickerCraftModal'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SellToVaultModal } from '../vault/SellToVaultModal'
import type { InventoryViewFilters } from '../../lib/inventoryFilters'
import type { SellCandidate } from '../../lib/sell'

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
      <InventoryFilterDrawer
        open={filtersOpen}
        onClose={() => onCloseFilters()}
        filters={filters}
        categories={categories}
        onChange={onFiltersChange}
      />

      <InstanceDetailDrawer
        open={detailEntry != null}
        entry={detailEntry}
        lockers={lockers.map((locker) => ({ id: locker.id, name: locker.name }))}
        worldTimeMs={worldTimeMs}
        onClose={() => onCloseDetail()}
        onSell={onSellFromDrawer}
        onMove={onMoveFromDrawer}
        onApplySticker={onStickerFromDrawer}
        onCertify={onCertifyFromDrawer}
      />

      <SellToVaultModal
        open={sellOpen}
        onClose={() => onCloseSell()}
        candidates={sellCandidates}
        initialSelection={sellInitial}
        worldTimeMs={worldTimeMs}
      />

      <MoveToLockerModal
        open={moveOpen}
        onClose={() => onCloseMove()}
        sources={moveSources}
        lockers={lockers}
      />

      <StickerCraftModal
        open={stickerOpen}
        onClose={() => onCloseSticker()}
        instance={stickerEntry}
      />

      <CuratorCertifyModal
        open={certifyOpen}
        onClose={() => onCloseCertify()}
        instance={certifyEntry}
      />

      <AutoFileRulesPanel
        open={rulesOpen}
        onClose={() => onCloseRules()}
        categories={categories}
        lockers={lockers}
        inventoryItems={items}
      />

      <BulkMarketLinksModal
        open={bulkLinksOpen}
        onClose={() => onCloseBulkLinks()}
        entries={bulkLinks.entries}
        title={bulkLinks.title}
        description={bulkLinks.description}
      />

      <ConfirmDialog
        open={cancelOpen}
        onClose={() => onCloseCancel()}
        onConfirm={() => onConfirmCancelOrders()}
        title="Cancel open orders?"
        description={`Cancel ${uniqueEscrowOrderIds(cancelEntries).length} order(s) and release their escrowed cash/items. Any remaining unfilled quantity returns to your inventory.`}
        confirmLabel="Cancel orders"
        variant="danger"
        loading={cancelling}
      />
    </>
  )
}
