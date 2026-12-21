import { useEffect, useRef, useState } from 'react'
import { Check, ChevronDown, Clock3, Gauge } from 'lucide-react'

import type { BootstrapResponse, WorldStatusResponse } from '../../api/types'
import { errorMessage } from '../../api/client'
import { useSetSpeed } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { formatWorldTime } from '../../lib/format'
import { useToast } from '../ui/ToastContext'

export interface WorldClockSpeedProps {
  bootstrap: BootstrapResponse | undefined
  status: WorldStatusResponse | undefined
  worldTime: number
}

/** Compact world clock + speed dropdown shared by the top bar and mobile drawer. */
export function WorldClockSpeed({ bootstrap, status, worldTime }: WorldClockSpeedProps) {
  const [open, setOpen] = useState(false)
  const menuRef = useRef<HTMLDivElement>(null)
  const setSpeed = useSetSpeed()
  const toast = useToast()
  const active = Boolean(status?.active_session)
  const catchingUp = Boolean(status?.catching_up)
  const speed = status?.speed ?? 1
  const presets = bootstrap?.clock.speed_presets ?? [1, 5, 10, 25, 100, 250, 1000]
  const disabled = !active || catchingUp || setSpeed.isPending

  useEffect(() => {
    if (!open) {
      return
    }
    const onDown = (event: MouseEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) {
        setOpen(false)
      }
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setOpen(false)
      }
    }
    document.addEventListener('mousedown', onDown)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDown)
      document.removeEventListener('keydown', onKey)
    }
  }, [open])

  const choose = (next: number) => {
    setOpen(false)
    if (next === speed) {
      return
    }
    setSpeed.mutate(next, {
      onSuccess: () => toast.success(`World speed set to x${next}`, 'World clock'),
      onError: (error) => toast.error(errorMessage(error), 'Could not change speed'),
    })
  }

  return (
    <div className="flex items-center gap-1.5">
      <div
        className="hidden items-center gap-1.5 rounded-full border border-line bg-raised/70 px-2.5 py-1.5 2xl:flex"
        title={`World time — advances while a session is active (${status ? formatWorldTime(worldTime) : '—'})`}
      >
        <Clock3 className="size-3.5 text-text3" aria-hidden />
        <span className="num text-[11px] font-medium whitespace-nowrap text-text2">
          {status ? formatWorldTime(worldTime) : '—'}
        </span>
      </div>
      <div className="relative" ref={menuRef}>
        <button
          type="button"
          onClick={() => !disabled && setOpen((value) => !value)}
          disabled={disabled}
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label={`World speed x${speed}${disabled ? ' (unavailable)' : ''}`}
          title={
            catchingUp
              ? 'Speed is locked to x1 while offline catch-up runs'
              : !active
                ? 'Start a profile session to control world speed'
                : 'Affects the whole world'
          }
          className={cn(
            'num inline-flex h-8 items-center gap-1.5 rounded-full border px-2.5 text-[11px] font-semibold transition-colors',
            disabled
              ? 'cursor-not-allowed border-line bg-raised/60 text-text3 opacity-70'
              : 'border-lavender-dim/30 bg-raised/80 text-lavender hover:border-lavender-dim/60',
          )}
        >
          <Gauge className="size-3.5" aria-hidden />
          <span>x{catchingUp ? 1 : speed}</span>
          <ChevronDown className="size-3" aria-hidden />
        </button>
        {open && (
          <div
            role="menu"
            aria-label="World speed presets"
            className="absolute top-full right-0 z-50 mt-2 w-56 animate-slide-up rounded-card border border-line-strong bg-[#221f2c] p-1.5 shadow-pop"
          >
            <p className="num px-2 py-1.5 text-[10px] leading-snug text-text2">
              World time {status ? formatWorldTime(worldTime) : '—'}
            </p>
            <p className="px-2 pb-1.5 text-[10px] leading-snug text-text3">
              Affects the whole world. Offline catch-up always runs at x1.
            </p>
            {presets.map((preset) => (
              <button
                key={preset}
                type="button"
                role="menuitemradio"
                aria-checked={preset === speed}
                onClick={() => choose(preset)}
                disabled={setSpeed.isPending}
                className={cn(
                  'flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors',
                  preset === speed
                    ? 'bg-purple/20 text-lavender'
                    : 'text-text2 hover:bg-white/5 hover:text-text',
                )}
              >
                <span className="num font-semibold">x{preset}</span>
                <span className="text-[10px] text-text3">
                  {preset === 1 ? 'Real-time' : `${preset}× game time`}
                </span>
                {preset === speed && <Check className="size-3.5" aria-hidden />}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  )
}
