import { Radio } from 'lucide-react'

import type { RumorRecord } from '../../api/types'
import { formatPercentBps, formatWorldTime } from '../../lib/format'
import { credibilityLabel, credibilityTone } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { ProgressBar } from '../ui/ProgressBar'

export function NewsRumorsPanel({ rumors }: { rumors: RumorRecord[] }) {
  return (
    <Panel
      title="Rumour mill"
      subtitle="Unresolved rumours with credibility tiers"
      icon={<Radio className="size-4" aria-hidden />}
    >
      {rumors.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
          No open rumours right now. The newsroom files new speculation each game day.
        </p>
      ) : (
        <ul className="space-y-2">
          {rumors.map((rumor) => (
            <li key={rumor.id} className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
              <div className="flex flex-wrap items-center justify-between gap-1.5">
                <Badge tone={credibilityTone(rumor.credibility_tier)}>
                  {credibilityLabel(rumor.credibility_tier)} ·{' '}
                  {formatPercentBps(rumor.credibility_bps, { signed: false, decimals: 0 })}
                </Badge>
                <span className="num text-[10px] text-text3">
                  {formatWorldTime(rumor.created_at_ms)}
                </span>
              </div>
              <p className="mt-1 text-[11px] leading-relaxed text-text2">{rumor.headline}</p>
              <ProgressBar
                value={rumor.credibility_bps}
                max={10_000}
                tone={
                  rumor.credibility_tier === 'high'
                    ? 'profit'
                    : rumor.credibility_tier === 'medium'
                      ? 'warn'
                      : 'loss'
                }
                size="xs"
                className="mt-1.5"
              />
            </li>
          ))}
        </ul>
      )}
    </Panel>
  )
}
