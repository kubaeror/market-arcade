import { useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { Bell, CheckCheck, ChevronRight } from 'lucide-react'

import type { NotificationItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDateTime } from '../../lib/format'
import { Drawer } from '../ui/Drawer'
import { EmptyState } from '../ui/States'
import { Button } from '../ui/Button'

type FilterTab = 'all' | 'orders' | 'portfolio' | 'quests' | 'market' | 'other'

const FILTERS: Array<{ id: FilterTab; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'orders', label: 'Orders' },
  { id: 'portfolio', label: 'Portfolio' },
  { id: 'quests', label: 'Quests' },
  { id: 'market', label: 'Market' },
  { id: 'other', label: 'Other' },
]

/** Maps a notification kind to its filter tab (exported for tests). */
export function notificationTabFor(kind: string): Exclude<FilterTab, 'all'> {
  const value = kind.toLowerCase()
  if (value.includes('trade_lock')) {
    // Trade-lock expiries are trade-offer lifecycle events, so they live in
    // Orders even though their deep link opens the Trade workspace.
    return 'orders'
  }
  if (
    value.includes('rival') ||
    value.includes('challenge') ||
    value.includes('league') ||
    value.includes('credit') ||
    value.includes('margin') ||
    value.includes('loan') ||
    value.includes('collateral') ||
    value.includes('liquidation') ||
    value.includes('prediction') ||
    value.includes('office') ||
    value.includes('guestbook')
  ) {
    return 'portfolio'
  }
  if (value.includes('quest') || value.includes('armory')) {
    return 'quests'
  }
  if (value.includes('offer') || value.includes('wanted') || value.includes('quiet') || value.includes('lot')) {
    return 'orders'
  }
  if (value.includes('market') || value.includes('trade') || value.includes('fill') || value.includes('order')) {
    return 'orders'
  }
  if (
    value.includes('vault') ||
    value.includes('promo') ||
    value.includes('code') ||
    value.includes('news') ||
    value.includes('gazette') ||
    value.includes('wire') ||
    value.includes('watchlist')
  ) {
    return 'market'
  }
  return 'other'
}

/** Deep links into the destination that owns each notification kind. */
export function deepLinkFor(kind: string): { to: string; label: string } {
  const value = kind.toLowerCase()
  if (value.includes('credit') || value.includes('margin') || value.includes('loan') || value.includes('collateral') || value.includes('liquidation')) {
    return { to: '/credit', label: 'Open Credit' }
  }
  if (value.includes('prediction')) {
    return { to: '/predictions', label: 'Open Predictions' }
  }
  if (value.includes('office') || value.includes('guestbook')) {
    return { to: '/office', label: 'Open Office' }
  }
  if (value.includes('league')) {
    return { to: '/portfolio?tab=league', label: 'Open League' }
  }
  if (value.includes('rival') || value.includes('challenge')) {
    return { to: '/portfolio?tab=rivals', label: 'Open Rivals' }
  }
  if (value.includes('gazette')) {
    return { to: '/news?tab=gazette', label: 'Read Gazette' }
  }
  if (value.includes('wire')) {
    return { to: '/news?tab=wires', label: 'Open Wires' }
  }
  if (value.includes('armory')) {
    return { to: '/armory', label: 'Open Armory' }
  }
  if (value.includes('quest') || value.includes('contract') || value.includes('job')) {
    return { to: '/quests', label: 'Open quests' }
  }
  if (value.includes('offer') || value.includes('wanted') || value.includes('quiet') || value.includes('lot')) {
    return { to: '/exchange', label: 'Open Exchange' }
  }
  if (value.includes('code')) {
    return { to: '/portfolio?tab=overview', label: 'View portfolio' }
  }
  if (value.includes('watchlist') || value.includes('promo') || value.includes('vault')) {
    return { to: '/vault', label: 'Open VAULT730' }
  }
  if (value.includes('trade_lock')) {
    return { to: '/trade', label: 'Open Trade' }
  }
  if (value.includes('market') || value.includes('order') || value.includes('trade') || value.includes('fill')) {
    return { to: '/market', label: 'Open Market' }
  }
  if (value.includes('news') || value.includes('headline') || value.includes('article')) {
    return { to: '/news', label: 'Open Newsroom' }
  }
  return { to: '/portfolio', label: 'Open portfolio' }
}

export function NotificationsDrawer({
  open,
  onClose,
  notifications,
  readIds,
  onMarkRead,
  onMarkAllRead,
}: {
  open: boolean
  onClose: () => void
  notifications: NotificationItem[]
  readIds: number[]
  onMarkRead: (id: number) => void
  onMarkAllRead: (ids: number[]) => void
}) {
  const [filter, setFilter] = useState<FilterTab>('all')
  const navigate = useNavigate()
  const readSet = useMemo(() => new Set(readIds), [readIds])
  const isRead = (item: NotificationItem) => item.read || readSet.has(item.id)
  const unread = notifications.filter((item) => !isRead(item))
  const filtered = notifications.filter(
    (item) => filter === 'all' || notificationTabFor(item.kind) === filter,
  )

  const markAll = () => {
    onMarkAllRead(notifications.map((item) => item.id))
  }

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="Notification center"
      subtitle={`${unread.length} unread · ${notifications.length} recent`}
      width="sm"
      footer={
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            fullWidth
            disabled={unread.length === 0}
            leftIcon={<CheckCheck className="size-3.5" />}
            onClick={markAll}
          >
            Mark all as read
          </Button>
        </div>
      }
    >
      <div className="mb-3 flex flex-wrap gap-1.5" role="group" aria-label="Filter notifications">
        {FILTERS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            aria-pressed={filter === tab.id}
            onClick={() => setFilter(tab.id)}
            className={cn(
              'rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors',
              filter === tab.id
                ? 'border-lavender-dim/45 bg-lavender-dim/12 text-lavender'
                : 'border-line bg-white/4 text-text2 hover:text-text',
            )}
          >
            {tab.label}
          </button>
        ))}
      </div>

      <p className="mb-2.5 text-[10px] leading-relaxed text-text3">
        Read state is saved to your profile on the server. Click a notification to mark it read and
        open its destination, or mark everything read below.
      </p>

      {filtered.length === 0 ? (
        <EmptyState
          icon={<Bell className="size-5" />}
          title={filter === 'all' ? 'No notifications yet' : 'Nothing in this category'}
          description="Fills, quests, offers, credit margin events, league results and world alerts involving your profile appear in this inbox."
        />
      ) : (
        <ul className="space-y-2">
          {filtered.map((item) => {
            const read = isRead(item)
            const link = deepLinkFor(item.kind)
            return (
              <li key={item.id}>
                <button
                  type="button"
                  onClick={() => {
                    onMarkRead(item.id)
                    onClose()
                    navigate(link.to)
                  }}
                  className={cn(
                    'group w-full rounded-card border px-3 py-2.5 text-left transition-colors',
                    read
                      ? 'border-line bg-surface/60 hover:border-line-strong'
                      : 'border-purple/35 bg-purple/[0.08] hover:border-purple/55',
                  )}
                >
                  <div className="flex items-start gap-2.5">
                    <span
                      aria-hidden
                      className={cn(
                        'mt-1.5 size-1.5 shrink-0 rounded-full',
                        read ? 'bg-text3/40' : 'bg-purple',
                      )}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <p className="truncate font-display text-xs font-semibold text-text">
                          {item.title}
                        </p>
                        {!read && (
                          <span className="shrink-0 text-[9px] font-semibold tracking-wide text-lavender-dim uppercase">
                            New
                          </span>
                        )}
                      </div>
                      <p className="mt-0.5 text-xs leading-relaxed text-text2">{item.message}</p>
                      <div className="mt-1.5 flex items-center justify-between gap-2 text-[10px] text-text3">
                        <span className="num">{formatDateTime(item.at_ms)}</span>
                        <span className="inline-flex items-center gap-0.5 text-lavender-dim opacity-80 group-hover:opacity-100">
                          {link.label}
                          <ChevronRight className="size-3" aria-hidden />
                        </span>
                      </div>
                    </div>
                  </div>
                </button>
              </li>
            )
          })}
        </ul>
      )}
    </Drawer>
  )
}
