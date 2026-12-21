import type { BadgeTone } from '../ui/Badge'
import type { ReplayEventKind } from '../../lib/replay'

export const KIND_META: Record<ReplayEventKind, { label: string; tone: BadgeTone }> = {
  big_print: { label: 'Big print', tone: 'lavender' },
  auction: { label: 'Auction / lot', tone: 'warn' },
  quiet_leak: { label: 'Quiet leak', tone: 'loss' },
  event: { label: 'Macro / news', tone: 'lavender-dim' },
  own_trade: { label: 'Your trade', tone: 'profit' },
}

export const EVENT_KIND_FILTERS: Array<{ id: ReplayEventKind | 'all'; label: string }> = [
  { id: 'all', label: 'All events' },
  { id: 'big_print', label: 'Big prints' },
  { id: 'auction', label: 'Auctions' },
  { id: 'quiet_leak', label: 'Quiet leaks' },
  { id: 'event', label: 'Macro / events' },
  { id: 'own_trade', label: 'Own trades' },
]
