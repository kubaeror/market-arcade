import { Flame } from 'lucide-react'

import type { BoomView, CampaignHeadline, WorldStatusResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, humanizeKey } from '../../lib/format'
import { CampaignBoomBadges } from '../storefront/CampaignBoomBadges'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { Countdown } from '../ui/Countdown'
import { ProgressBar } from '../ui/ProgressBar'

/** Calendar panel listing active booms and campaign headline from `/api/world/status`. */
export function CalendarBoomsPanel({
  booms,
  boomKinds,
  campaignHeadline,
  status,
  worldNow,
}: {
  booms: BoomView[]
  boomKinds: string[]
  campaignHeadline: CampaignHeadline | null
  status: WorldStatusResponse | undefined
  worldNow: number
}) {
  if (booms.length === 0 && boomKinds.length === 0 && !campaignHeadline) {
    return null
  }
  const subtitle =
    booms.length > 0
      ? `${booms.length} active boom${booms.length === 1 ? '' : 's'} affecting supply, demand and reference prices`
      : boomKinds.length > 0
        ? `${boomKinds.length} active boom signal${boomKinds.length === 1 ? '' : 's'}${campaignHeadline ? ' · campaign headline live' : ''}`
        : 'Active campaign headline — no boom supply/demand wave is running'
  return (
    <Panel
      title="Live booms & campaigns"
      subtitle={subtitle}
      icon={<Flame className="size-4" aria-hidden />}
      tone="lavender-dim"
      data-testid="calendar-booms-panel"
    >
      <div className="space-y-3">
        {status && <CampaignBoomBadges status={status} />}
        {booms.length > 0 ? (
          <div className="grid gap-3 md:grid-cols-2">
            {booms.map((boom) => (
              <article
                key={boom.id}
                className={cn(
                  'rounded-card border p-3',
                  boom.is_bust
                    ? 'border-warn/30 bg-warn/[0.04]'
                    : 'border-purple/25 bg-purple/[0.05]',
                )}
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="flex flex-wrap items-center gap-1.5 font-display text-sm font-semibold text-text">
                      {boom.title}
                      <Badge tone={boom.is_bust ? 'warn' : 'profit'}>
                        {boom.is_bust ? 'Bust wave' : humanizeKey(boom.phase)}
                      </Badge>
                    </p>
                    <p className="mt-1 text-[11px] leading-relaxed text-text2">
                      {boom.description}
                    </p>
                  </div>
                  <div className="rounded-card border border-line bg-bg/50 px-2.5 py-1.5 text-right">
                    <p className="text-micro tracking-wide text-text3 uppercase">Ends in</p>
                    <Countdown
                      targetMs={boom.ends_at_ms}
                      nowMs={worldNow}
                      className="text-xs font-semibold text-text"
                    />
                  </div>
                </div>
                <div className="mt-2.5 flex flex-wrap gap-1">
                  {[...boom.categories, ...boom.collections, ...boom.targets]
                    .slice(0, 5)
                    .map((target) => (
                      <Badge key={target} tone="outline" className="text-micro">
                        {humanizeKey(target)}
                      </Badge>
                    ))}
                </div>
                <div className="mt-2.5">
                  <div className="mb-1 flex items-center justify-between text-[10px] text-text3">
                    <span>Boom progress</span>
                    <span className="num">{formatPercentBps(boom.progress_bps, { signed: false, decimals: 0 })}</span>
                  </div>
                  <ProgressBar value={boom.progress_bps} max={10_000} tone="lavender-dim" size="xs" />
                </div>
                <p className="num mt-2 flex flex-wrap gap-x-3 gap-y-1 text-[10px] text-text3">
                  <span>
                    Reference{' '}
                    {formatPercentBps(boom.reference_rise_bps, {
                      signed: true,
                      decimals: 1,
                      trim: true,
                    })}
                  </span>
                  <span>
                    Demand{' '}
                    {formatPercentBps(boom.demand_rise_bps, {
                      signed: true,
                      decimals: 1,
                      trim: true,
                    })}
                  </span>
                  <span>
                    Supply wave {boom.supply_injected_qty}/{boom.supply_wave_qty}
                  </span>
                </p>
              </article>
            ))}
          </div>
        ) : boomKinds.length > 0 ? (
          <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
            Boom signal active ({boomKinds.map(humanizeKey).join(', ')}). Detailed boom wave cards
            are not included in this status snapshot.
          </p>
        ) : (
          <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
            No boom supply/demand wave is active right now. Upcoming booms appear on the calendar
            below when scheduled.
          </p>
        )}
      </div>
    </Panel>
  )
}
