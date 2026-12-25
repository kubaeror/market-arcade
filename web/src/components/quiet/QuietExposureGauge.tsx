import { AlertTriangle, Eye, Info } from 'lucide-react'

import type { QuietExposureView } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatRateBps } from '../../lib/format'
import { exposureBand } from '../../lib/quiet'
import { Badge } from '../ui/Badge'
import { ProgressBar } from '../ui/ProgressBar'
import { Tooltip } from '../ui/Tooltip'

export function QuietExposureGauge({ exposure }: { exposure: QuietExposureView }) {
  const band = exposureBand(exposure.exposure, exposure.cooling_off_threshold)
  const thresholdPct = Math.min(100, exposure.cooling_off_threshold)
  const resumePct = Math.min(100, exposure.resume_threshold)

  return (
    <div className="space-y-3" data-testid="quiet-exposure-gauge">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="micro-label flex items-center gap-1.5 text-text3">
            <Eye className="size-3.5" aria-hidden /> Exposure
            <Tooltip content="Exposure rises with trade size, counterparty risk and repeat activity; it decays each game day, faster with Cipher trust. At the cooling-off threshold new Quiet deals are paused until exposure falls below the resume threshold.">
              <span className="inline-flex cursor-help text-text3">
                <Info className="size-3.5" aria-hidden />
              </span>
            </Tooltip>
          </p>
          <div className="mt-1 flex items-baseline gap-2">
            <span className="num font-display text-3xl font-bold text-text">{exposure.exposure}</span>
            <span className="text-xs text-text3">/ 100</span>
            <Badge tone={band.tone}>{band.label}</Badge>
          </div>
        </div>
        <div className="text-right text-body-lg text-text3">
          <p>
            Cooling-off at <span className="num text-text2">{exposure.cooling_off_threshold}</span> · resume below{' '}
            <span className="num text-text2">{exposure.resume_threshold}</span>
          </p>
          <p className="mt-0.5">
            Leaks attributed: <span className="num text-text2">{exposure.leak_count}</span>
            {exposure.penalty_bps > 0 && (
              <>
                {' '}
                · margin penalty <span className="num text-warn">+{formatRateBps(exposure.penalty_bps, 1)}</span>
              </>
            )}
          </p>
        </div>
      </div>

      <div className="relative">
        <ProgressBar value={Math.min(100, Math.max(0, exposure.exposure))} max={100} tone={band.tone} size="md" />
        <span
          aria-hidden
          className="pointer-events-none absolute top-1/2 h-4 w-px -translate-y-1/2 bg-warn/80"
          style={{ left: `${thresholdPct}%` }}
        />
        <span
          aria-hidden
          className="pointer-events-none absolute top-1/2 h-3 w-px -translate-y-1/2 bg-profit/70"
          style={{ left: `${resumePct}%` }}
        />
      </div>
      <p className="text-body-lg leading-relaxed text-text3">{band.description}</p>

      {exposure.cooling_off && (
        <div
          role="alert"
          className={cn(
            'flex items-start gap-2 rounded-card border border-loss/35 bg-loss/10 px-3 py-2.5 text-xs text-loss',
          )}
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
          <div>
            <p className="font-display font-semibold">Cooling-off active</p>
            <p className="mt-0.5 text-body-lg leading-relaxed text-text2">
              Cipher has paused new Quiet bids, asks and deals. Exposure decays each game day; trades resume once it
              falls below {exposure.resume_threshold}.
            </p>
          </div>
        </div>
      )}
    </div>
  )
}
