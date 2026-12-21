import type { OrderSide } from '../../../api/types'
import type { OwnedInventoryState } from './useOwnedInventory'

export interface TicketModeProps {
  sku: string
  side: OrderSide
  stackable: boolean
  bestBidCents: number | null
  bestAskCents: number | null
  referenceCents: number
  lastCents: number | null
  owned: OwnedInventoryState
  selectedIds: string[]
  onSelectedIdsChange: (ids: string[]) => void
}
