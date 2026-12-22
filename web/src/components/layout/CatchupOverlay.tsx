import { createPortal } from 'react-dom'
import { Clock3, FastForward } from 'lucide-react'

import type { CatchupProgress } from '../../api/types'
import { formatPercentBps, formatQty } from '../../lib/format'
import { ProgressBar } from '../ui/ProgressBar'

export function CatchupOverlay({
  profileName,
  progress,
}: {
  profileName: string
  progress: CatchupProgress | null | undefined
}) {
  if (typeof document === 'undefined') {
    return null
  }
  const bps = progress?.progress_bps ?? 0
  return createPortal(
    <div
      className="fixed inset-0 z-[70] flex items-center justify-center bg-[#07090c]/92 p-4 backdrop-blur-md"
      role="dialog"
      aria-modal="true"
      aria-labelledby="catchup-title"
      aria-describedby="catchup-desc"
    >
      <div className="panel-surface w-full max-w-md p-6 text-center">
        <div className="relative mx-auto flex size-16 items-center justify-center rounded-2xl border border-lavender/30 bg-lavender/8 text-lavender">
          <img src="/vault-mark.svg" alt="" className="size-10 opacity-80" />
          <Clock3
            className="absolute -right-2 -bottom-2 size-6 rounded-full border border-line bg-surface p-1 text-lavender-dim"
            aria-hidden
          />
        </div>
        <p className="micro-label mt-4 text-lavender">Offline catch-up · x1</p>
        <h2 id="catchup-title" className="mt-1.5 font-display text-xl font-bold tracking-tight">
          Catching the world up for {profileName}
        </h2>
        <p id="catchup-desc" className="mt-2 text-xs leading-relaxed text-text2">
          While you were away the world kept moving. The engine replays missed ticks at exactly x1 so
          the result matches live play. Writable actions unlock as soon as catch-up finishes.
        </p>
        <div className="mt-5 space-y-2">
          <ProgressBar value={bps} max={10_000} tone="lavender" size="md" />
          <div className="num flex items-center justify-between text-[11px] text-text2">
            <span>
              {progress
                ? `${formatQty(progress.processed_ticks)} / ${formatQty(progress.total_ticks)} ticks`
                : 'Preparing catch-up…'}
            </span>
            <span className="font-semibold text-lavender">
              {formatPercentBps(bps, { signed: false, decimals: 1 })}
            </span>
          </div>
        </div>
        <div className="mt-5 flex items-center justify-center gap-1.5 text-[11px] text-text3">
          <FastForward className="size-3.5" aria-hidden />
          An Offline Report will open when the replay completes.
        </div>
      </div>
    </div>,
    document.body,
  )
}
