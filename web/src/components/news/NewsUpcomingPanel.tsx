import { Link } from 'react-router-dom'
import { ArrowRight, CalendarClock, Flame } from 'lucide-react'

import type { KnownEvent, WorldEvent } from '../../api/types'
import { formatWorldTime, humanizeKey } from '../../lib/format'
import { Panel } from '../ui/Card'
import { Countdown } from '../ui/Countdown'
import { SkeletonRows } from '../ui/Skeleton'

export function NewsUpcomingPanel({
  loading,
  activeEvents,
  upcoming,
  worldNow,
}: {
  loading: boolean
  activeEvents: WorldEvent[]
  upcoming: KnownEvent[]
  worldNow: number
}) {
  return (
    <Panel
      title="Upcoming calendar"
      subtitle="Known scheduled events and active policies"
      icon={<CalendarClock className="size-4" aria-hidden />}
      tone="lavender"
      action={
        <Link
          to="/news?tab=calendar"
          className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
        >
          Calendar <ArrowRight className="size-3" aria-hidden />
        </Link>
      }
    >
      {loading ? (
        <SkeletonRows rows={4} label="Loading upcoming events…" />
      ) : activeEvents.length === 0 && upcoming.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
          No scheduled events in view. The world director can trigger flash events and macro
          policies at any 12h slot.
        </p>
      ) : (
        <ul className="space-y-1.5 text-xs">
          {activeEvents.slice(0, 3).map((event) => (
            <li
              key={event.id}
              className="flex items-center justify-between gap-2 rounded-lg border border-lavender/20 bg-lavender/[0.04] px-2.5 py-1.5"
            >
              <span className="min-w-0">
                <span className="flex items-center gap-1.5 truncate font-medium text-text">
                  <Flame className="size-3 text-lavender" aria-hidden /> {event.name}
                </span>
                <span className="text-[10px] text-text3">{humanizeKey(event.tier)} · active</span>
              </span>
              <Countdown
                targetMs={event.end_at_ms}
                nowMs={worldNow}
                prefix="ends"
                className="shrink-0 font-semibold text-lavender"
              />
            </li>
          ))}
          {upcoming.map((event) => (
            <li
              key={event.template_id}
              className="flex items-center justify-between gap-2 rounded-lg border border-line bg-bg/40 px-2.5 py-1.5"
            >
              <span className="min-w-0">
                <span className="block truncate font-medium text-text">{event.name}</span>
                <span className="num text-[10px] text-text3">
                  {formatWorldTime(event.starts_at_ms)}
                </span>
              </span>
              <Countdown
                targetMs={event.starts_at_ms}
                nowMs={worldNow}
                prefix="in"
                className="shrink-0 font-semibold text-lavender-dim"
              />
            </li>
          ))}
        </ul>
      )}
    </Panel>
  )
}
