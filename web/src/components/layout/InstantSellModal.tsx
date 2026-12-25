import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { Zap } from 'lucide-react'

import { useInventoryList } from '../../hooks/inventoryQueries'
import { sellCandidateFromInventory } from '../../lib/sell'
import { Modal } from '../ui/Modal'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Button } from '../ui/Button'
import { SellToVaultModal } from '../vault/SellToVaultModal'

/** Header "⚡ Instant Sell" flow: opens the shared sell-to-VAULT730 buyback modal. */
export function InstantSellModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const inventory = useInventoryList({ group_by: 'none' }, open)
  const candidates = useMemo(
    () => (inventory.data?.items ?? []).map(sellCandidateFromInventory),
    [inventory.data?.items],
  )

  if (open && inventory.isLoading && !inventory.data) {
    return (
      <Modal
        open={open}
        onClose={onClose}
        title={
          <span className="flex items-center gap-2">
            <Zap className="size-4 fill-current text-mint" aria-hidden /> Instant Sell
          </span>
        }
        description="Loading your inventory for an instant Vault Balance quote…"
        size="lg"
      >
        <SkeletonRows rows={6} label="Loading sell preview…" />
      </Modal>
    )
  }

  if (open && inventory.isError && candidates.length === 0) {
    return (
      <Modal
        open={open}
        onClose={onClose}
        title={
          <span className="flex items-center gap-2">
            <Zap className="size-4 fill-current text-mint" aria-hidden /> Instant Sell
          </span>
        }
        description="Could not load your inventory for a buyback quote."
        size="lg"
        footer={
          <Button variant="ghost" onClick={onClose}>
            Close
          </Button>
        }
      >
        <ErrorState
          error={inventory.error}
          title="Could not load your inventory"
          onRetry={() => void inventory.refetch()}
          compact
        />
      </Modal>
    )
  }

  if (open && !inventory.isLoading && !inventory.isError && candidates.length === 0) {
    return (
      <Modal
        open={open}
        onClose={onClose}
        title={
          <span className="flex items-center gap-2">
            <Zap className="size-4 fill-current text-mint" aria-hidden /> Instant Sell
          </span>
        }
        description="Sell owned skins, stickers, cases and capsules to VAULT730 for instant Vault Balance credit."
        size="lg"
        footer={
          <Button variant="ghost" onClick={onClose}>
            Close
          </Button>
        }
      >
        <EmptyState
          title="Nothing to sell yet"
          description="Buy something on the Market or from the VAULT730 storefront, then come back here to get an instant buyback quote."
          action={
            <Link
              to="/market"
              onClick={onClose}
              className="text-xs font-semibold text-lavender-dim hover:underline"
            >
              Browse the Market
            </Link>
          }
        />
      </Modal>
    )
  }

  return <SellToVaultModal open={open} onClose={onClose} candidates={candidates} />
}
