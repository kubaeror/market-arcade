import { Link } from 'react-router-dom'
import { Flame, Timer, Zap } from 'lucide-react'

import type { WorldStatusResponse } from '../../api/types'
import { useWorldStatus } from '../../hooks/queries'
import { useWorldClock } from '../../hooks/useWorldClock'
import { cn } from '../../lib/cn'
import { humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Countdown } from '../ui/Countdown'

/**
 * Compact live campaign headline + active boom badges from `/api/world/status`.
 * Renders nothing when no campaign or boom is active — never invents promo data.
 * Pass `status` when the caller already has it to avoid a duplicate subscription.
 */
export function CampaignBoomBadges(props: CampaignBoomBadgesProps) {
  if (props.status !== undefined) {
    return (
      <CampaignBoomBadgesView
        status={props.status}
        maxBooms={props.maxBooms}
        className={props.className}
      />
    )
  }
  return <CampaignBoomBadgesLive maxBooms={props.maxBooms} className={props.className} />
}

interface CampaignBoomBadgesProps {
  status?: WorldStatusResponse
  maxBooms?: number
  className?: string
}

function CampaignBoomBadgesLive({
  maxBooms,
  className,
}: {
  maxBooms?: number
  className?: string
}) {
  const statusQuery = useWorldStatus()
  return <CampaignBoomBadgesView status={statusQuery.data} maxBooms={maxBooms} className={className} />
}

function CampaignBoomBadgesView({
  status,
  maxBooms = 2,
  className,
}: {
  status: WorldStatusResponse | undefined
  maxBooms?: number
  className?: string
}) {
  const worldTime = useWorldClock(
    status?.world_time_ms,
    status?.speed ?? 1,
    Boolean(status?.active_session),
    Boolean(status?.catching_up),
  )
  const summary = status?.campaign_summary
  const headline = summary?.headline ?? null
  const booms = (status?.active_booms ?? [])
    .filter((boom) => boom.active !== false)
    .slice(0, maxBooms)
  const boomKinds = summary?.active_boom_kinds ?? status?.active_boom_kinds ?? []

  if (!status || (!headline && booms.length === 0 && boomKinds.length === 0)) {
    return null
  }

  return (
    <div
      className={cn('flex flex-wrap items-center gap-1.5', className)}
      data-testid="campaign-boom-badges"
    >
      {headline && (
        <Link
          to={`/vault?campaign=${encodeURIComponent(headline.id)}&promo_only=true`}
          className="inline-flex items-center gap-1.5 rounded-full border border-purple/40 bg-purple/15 px-2.5 py-1 text-[11px] text-lavender transition-colors hover:border-purple/60 hover:bg-purple/20"
          title={`${headline.title} · ${headline.badge}`}
        >
          <Zap className="size-3 fill-current text-mint" aria-hidden />
          <span className="font-semibold">{headline.title}</span>
          {headline.badge && (
            <span className="rounded bg-purple/30 px-1 py-px text-micro font-bold">
              {headline.badge}
            </span>
          )}
          <span className="inline-flex items-center gap-0.5 text-text2">
            <Timer className="size-2.5" aria-hidden />
            <Countdown targetMs={headline.ends_at_ms} nowMs={worldTime} />
          </span>
        </Link>
      )}
      {booms.map((boom) => (
        <span
          key={boom.id}
          title={boom.description}
          className={cn(
            'inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px]',
            boom.is_bust
              ? 'border-warn/40 bg-warn/10 text-warn'
              : 'border-mint/30 bg-mint/8 text-mint',
          )}
        >
          <Flame className="size-3 shrink-0" aria-hidden />
          <span className="font-semibold">{boom.title}</span>
          {boom.is_bust && (
            <Badge tone="warn" className="px-1 py-0 text-micro">
              Bust
            </Badge>
          )}
          <span className="text-text3">ends in</span>
          <Countdown
            targetMs={boom.ends_at_ms}
            nowMs={worldTime}
            className="text-lavender"
          />
        </span>
      ))}
      {booms.length === 0 &&
        boomKinds.slice(0, 1).map((kind) => (
          <Badge key={kind} tone="profit">
            <Flame className="size-3" aria-hidden /> {humanizeKey(kind)}
          </Badge>
        ))}
    </div>
  )
}
