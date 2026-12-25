import { cn } from '../../lib/cn'
import { formatWorldTime } from '../../lib/format'
import type { ReplayEventKind, ReplayEventOption } from '../../lib/replay'
import { Badge } from '../ui/Badge'
import { SkeletonRows } from '../ui/Skeleton'
import { EVENT_KIND_FILTERS, KIND_META } from './replayUi'

export function ReplayEventList({
  loadingEmpty,
  filteredEvents,
  selectedEventId,
  kindFilter,
  onKindFilterChange,
  onSelectEvent,
}: {
  loadingEmpty: boolean
  filteredEvents: ReplayEventOption[]
  selectedEventId: string | null
  kindFilter: ReplayEventKind | 'all'
  onKindFilterChange: (kind: ReplayEventKind | 'all') => void
  onSelectEvent: (event: ReplayEventOption) => void
}) {
  return (
          <section className="panel-surface overflow-hidden xl:sticky xl:top-[var(--shell-sticky-top)]">
            <header className="border-b border-line px-4 py-3">
              <h2 className="font-display text-sm font-semibold text-text">Events</h2>
              <p className="text-[11px] text-text3">
                Pick a recent big print, auction, leak, macro story or your own fill
              </p>
              <div className="mt-2 flex flex-wrap gap-1">
                {EVENT_KIND_FILTERS.map((entry) => (
                  <button
                    key={entry.id}
                    type="button"
                    aria-pressed={kindFilter === entry.id}
                    onClick={() => onKindFilterChange(entry.id)}
                    className={cn(
                      'rounded-full border px-2 py-0.5 text-[10px] font-medium transition-colors',
                      kindFilter === entry.id
                        ? 'border-lavender-dim/40 bg-lavender-dim/12 text-lavender-dim'
                        : 'border-line bg-white/4 text-text3 hover:text-text2',
                    )}
                  >
                    {entry.label}
                  </button>
                ))}
              </div>
            </header>
            <div className="max-h-[680px] overflow-y-auto p-2.5">
              {loadingEmpty ? (
                <SkeletonRows rows={8} label="Loading replay events…" />
              ) : filteredEvents.length === 0 ? (
                <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-[11px] text-text3">
                  No events match this filter yet. Big prints, auction settlements, Quiet Desk leaks,
                  macro headlines and your own fills will appear as the world ticks.
                </p>
              ) : (
                <ul className="space-y-1.5">
                  {filteredEvents.map((event) => {
                    const meta = KIND_META[event.kind]
                    const active = event.id === selectedEventId
                    return (
                      <li key={event.id}>
                        <button
                          type="button"
                          onClick={() => onSelectEvent(event)}
                          aria-pressed={active}
                          className={cn(
                            'w-full rounded-card border p-2.5 text-left transition-colors',
                            active
                              ? 'border-lavender-dim/50 bg-lavender-dim/[0.07]'
                              : 'border-line bg-bg/35 hover:border-line-strong hover:bg-white/[0.025]',
                          )}
                        >
                          <div className="flex flex-wrap items-center justify-between gap-1.5">
                            <Badge tone={meta.tone} className="px-1.5 py-0 text-micro">
                              {meta.label}
                            </Badge>
                            <span className="num text-micro text-text3">
                              {formatWorldTime(event.atMs)}
                            </span>
                          </div>
                          <p className="mt-1 line-clamp-2 text-[11px] leading-snug font-medium text-text">
                            {event.label}
                          </p>
                          <p className="mt-0.5 line-clamp-1 text-[10px] text-text3">{event.detail}</p>
                        </button>
                      </li>
                    )
                  })}
                </ul>
              )}
            </div>
          </section>
  )
}
