import { useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { Bell, CheckCheck, ChevronRight } from 'lucide-react'

import type { NotificationItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDateTime } from '../../lib/format'
import { Drawer } from '../ui/Drawer'
import { EmptyState } from '../ui/States'
import { Button } from '../ui/Button'

type FilterTab = 'all' | 'orders' | 'quests' | 'market' | 'other'

const FILTERS: Array<{ id: FilterTab; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'orders', label: 'Offers' },
  { id: 'quests', label: 'Quests' },
  { id: 'market', label: 'Market' },
  { id: 'other', label: 'Other' },
]

function classify(kind: string): Exclude<FilterTab, 'all'> {
  const value = kind.toLowerCase()
  if (value.includes('quest') || value.includes('challenge') || value.includes('armory')) {
    return 'quests'
  }
  if (value.includes('market') || value.includes('trade') || value.includes('fill') || value.includes('order')) {
    return 'orders'
  }
  if (
    value.includes('vault') ||
    value.includes('promo') ||
    value.includes('code') ||
    value.includes('news') ||
    value.includes('lot')
  ) {
    return 'market'
  }
  return 'other'
}

function deepLinkFor(kind: string): { to: string; label: string } {
  const value = kind.toLowerCase()
  if (value.includes('quest') || value.includes('challenge')) {
    return { to: '/quests', label: 'Open quests' }
  }
  if (value.includes('armory')) {
    return { to: '/armory', label: 'Open Armory' }
  }
  if (value.includes('offer') || value.includes('wanted') || value.includes('quiet') || value.includes('lot')) {
    return { to: '/exchange', label: 'Open Exchange' }
  }
  if (value.includes('code')) {
    return { to: '/portfolio', label: 'View portfolio' }
  }
  if (value.includes('watchlist') || value.includes('promo') || value.includes('vault')) {
    return { to: '/vault730', label: 'Open VAULT730' }
  }
  if (value.includes('market') || value.includes('order') || value.includes('trade') || value.includes('fill')) {
    return { to: '/market', label: 'Open Market' }
  }
  if (value.includes('news') || value.includes('gazette') || value.includes('wire')) {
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
    (item) => filter === 'all' || classify(item.kind) === filter,
  )

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="Notifications"
      subtitle={`${unread.length} unread · ${notifications.length} recent`}
      width="sm"
      footer={
        <Button
          variant="secondary"
          size="sm"
          fullWidth
          disabled={unread.length === 0}
          leftIcon={<CheckCheck className="size-3.5" />}
          onClick={() => onMarkAllRead(notifications.map((item) => item.id))}
        >
          Mark all as read
        </Button>
      }
    >
      <div className="mb-3 flex flex-wrap gap-1.5">
        {FILTERS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            onClick={() => setFilter(tab.id)}
            className={cn(
              'rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors',
              filter === tab.id
                ? 'border-cyan/40 bg-cyan/12 text-cyan'
                : 'border-line bg-white/4 text-text2 hover:text-text',
            )}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {filtered.length === 0 ? (
        <EmptyState
          icon={<Bell className="size-5" />}
          title="No notifications here"
          description="Fills, quests, offers and world alerts involving your profile will appear in this inbox."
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
                      : 'border-cyan/25 bg-cyan/[0.045] hover:border-cyan/45',
                  )}
                >
                  <div className="flex items-start gap-2.5">
                    <span
                      aria-hidden
                      className={cn(
                        'mt-1.5 size-1.5 shrink-0 rounded-full',
                        read ? 'bg-text3/40' : 'bg-cyan',
                      )}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <p className="truncate font-display text-xs font-semibold text-text">
                          {item.title}
                        </p>
                        {!read && (
                          <span className="shrink-0 text-[9px] font-semibold tracking-wide text-cyan uppercase">
                            New
                          </span>
                        )}
                      </div>
                      <p className="mt-0.5 text-xs leading-relaxed text-text2">{item.message}</p>
                      <div className="mt-1.5 flex items-center justify-between gap-2 text-[10px] text-text3">
                        <span className="num">{formatDateTime(item.at_ms)}</span>
                        <span className="inline-flex items-center gap-0.5 text-cyan opacity-80 group-hover:opacity-100">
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
