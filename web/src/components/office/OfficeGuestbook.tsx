import { MessageSquareQuote, RefreshCw, Users } from 'lucide-react'

import type { OfficeGuestNote } from '../../api/types'
import { formatDateTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { EmptyState } from '../ui/States'

export function OfficeGuestbook({
  notes,
  visits,
  lastRefreshMs,
  onRefresh,
  refreshing = false,
  canRefresh = true,
}: {
  notes: OfficeGuestNote[]
  visits: number
  lastRefreshMs?: number
  onRefresh?: () => void
  refreshing?: boolean
  canRefresh?: boolean
}) {
  const sorted = [...notes].sort((a, b) => b.id - a.id)
  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender">
            <MessageSquareQuote className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Guestbook</h2>
            <p className="flex items-center gap-1 text-[11px] text-text3">
              <Users className="size-3" aria-hidden /> {visits} visit{visits === 1 ? '' : 's'} ·
              contacts and rivals comment on your public office
            </p>
          </div>
        </div>
        {onRefresh && canRefresh && (
          <Button
            variant="secondary"
            size="sm"
            onClick={onRefresh}
            loading={refreshing}
            leftIcon={<RefreshCw className="size-3.5" />}
          >
            Refresh notes
          </Button>
        )}
      </header>
      <div className="p-4">
        {sorted.length === 0 ? (
          <EmptyState
            title="No guestbook notes yet"
            description="Refresh the guestbook to let unlocked contacts and rival firms leave deterministic comments based on your public office contents."
            action={
              onRefresh && canRefresh ? (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={onRefresh}
                  loading={refreshing}
                  leftIcon={<RefreshCw className="size-3.5" />}
                >
                  Invite visitors
                </Button>
              ) : undefined
            }
          />
        ) : (
          <ul className="space-y-2">
            {sorted.map((note) => (
              <li
                key={note.id}
                className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-xs"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    <span className="font-display text-xs font-semibold text-text">
                      {note.author_name}
                    </span>
                    <Badge
                      tone={
                        note.author_kind === 'rival'
                          ? 'warn'
                          : note.author_kind === 'contact'
                            ? 'lavender-dim'
                            : 'neutral'
                      }
                      className="px-1.5 py-0 text-[9px]"
                    >
                      {humanizeKey(note.author_kind)}
                    </Badge>
                    {note.tone && (
                      <span className="text-[10px] text-text3">· {note.tone}</span>
                    )}
                  </div>
                  <span className="num text-[10px] text-text3">{formatDateTime(note.at_ms)}</span>
                </div>
                <p className="mt-1 leading-relaxed text-text2">“{note.text}”</p>
              </li>
            ))}
          </ul>
        )}
        {lastRefreshMs != null && lastRefreshMs > 0 && (
          <p className="num mt-2 text-[10px] text-text3">
            Last guestbook refresh {formatDateTime(lastRefreshMs)}
          </p>
        )}
      </div>
    </section>
  )
}
