import { ArrowDownWideNarrow, ArrowUpWideNarrow, Users } from 'lucide-react'

import type { BattleMode } from '../../api/games'
import { cn } from '../../lib/cn'
import { Badge } from '../ui/Badge'

export interface BattleModeSelectorProps {
  mode: BattleMode
  onModeChange: (mode: BattleMode) => void
  opponents: number
  onOpponentsChange: (opponents: number) => void
  disabled?: boolean
  className?: string
}

const MODES: Array<{
  value: BattleMode
  label: string
  shortRule: string
  rule: string
  icon: typeof ArrowUpWideNarrow
}> = [
  {
    value: 'highest',
    label: 'Highest',
    shortRule: 'Highest wins',
    rule: 'Highest total wins',
    icon: ArrowUpWideNarrow,
  },
  {
    value: 'underdog',
    label: 'Underdog',
    shortRule: 'Lowest wins',
    rule: 'Lowest total wins',
    icon: ArrowDownWideNarrow,
  },
]

const OPPONENTS: Array<{ value: number; label: string; detail: string }> = [
  { value: 1, label: '1v1', detail: 'You + 1 bot' },
  { value: 2, label: '3-way', detail: 'You + 2 bots' },
  { value: 3, label: '4-way', detail: 'You + 3 bots' },
]

/** Case Battle mode and table-size selector. Both modes share identical entry
 * fees and independent case drop odds; only the winner ordering changes. */
export function BattleModeSelector({
  mode,
  onModeChange,
  opponents,
  onOpponentsChange,
  disabled = false,
  className,
}: BattleModeSelectorProps) {
  const activeMode = MODES.find((item) => item.value === mode) ?? MODES[0]
  const ActiveIcon = activeMode.icon

  return (
    <section
      aria-label="Battle mode and table size"
      data-testid="battle-mode-selector"
      className={cn(
        'min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card',
        className,
      )}
    >
      <header>
        <h2 className="font-display text-sm font-semibold text-text">Battle mode</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Free-for-all Case Battles. Mode does not change odds or fees — both modes share the
          same explicit case drop tables and the same entry fee per seat.
        </p>
      </header>

      <div role="group" aria-label="Winner mode" className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {MODES.map((item) => {
          const Icon = item.icon
          const active = item.value === mode
          return (
            <button
              key={item.value}
              type="button"
              aria-label={item.label}
              aria-pressed={active}
              disabled={disabled}
              onClick={() => onModeChange(item.value)}
              className={cn(
                'flex min-w-0 items-start gap-2.5 rounded-card border px-3 py-2.5 text-left transition-colors disabled:opacity-50',
                active
                  ? 'border-lavender-dim/60 bg-lavender-dim/10 text-text'
                  : 'border-line bg-bg/40 text-text2 hover:border-line-strong hover:text-text',
              )}
            >
              <Icon
                className={cn('mt-0.5 size-4 shrink-0', active ? 'text-lavender' : 'text-text3')}
                aria-hidden
              />
              <span className="min-w-0">
                <span className="flex flex-wrap items-center gap-1.5">
                  <span className="font-display text-sm font-semibold">{item.label}</span>
                  {active && <Badge tone="lavender">Selected</Badge>}
                </span>
                <span className="mt-0.5 block text-[11px] text-text3">{item.shortRule}</span>
              </span>
            </button>
          )
        })}
      </div>

      <div className="rounded-card border border-line/70 bg-bg/30 px-3 py-2 text-[11px] leading-relaxed text-text2">
        <p className="flex items-center gap-1.5 font-semibold text-text">
          <ActiveIcon className="size-3.5 text-lavender" aria-hidden />
          {activeMode.rule}
        </p>
        <p className="mt-1">
          Winner takes all items. Ties resolved by comparator/list then uniform draw — highest
          mode prefers the lexicographically higher sorted outcome vector, underdog prefers the
          lower one, then a uniform tie draw picks the winner. No split pot.
        </p>
        <p className="mt-1">
          All seat/case openings are independent random draws from each case&apos;s explicit
          odds; no predetermined winner. All seats pay the same entry fee.
        </p>
      </div>

      <div>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="flex items-center gap-1.5 text-xs font-semibold text-text">
            <Users className="size-3.5 text-lavender-dim" aria-hidden /> Opponents
          </h3>
          <span className="num text-[10px] text-text3">
            {opponents + 1} seats · seat 0 is you
          </span>
        </div>
        <div
          role="group"
          aria-label="Opponent count"
          className="mt-2 grid grid-cols-3 gap-2"
        >
          {OPPONENTS.map((item) => {
            const active = item.value === opponents
            return (
              <button
                key={item.value}
                type="button"
                aria-label={item.label}
                aria-pressed={active}
                disabled={disabled}
                onClick={() => onOpponentsChange(item.value)}
                className={cn(
                  'min-w-0 rounded-card border px-2 py-2 text-center transition-colors disabled:opacity-50',
                  active
                    ? 'border-lavender-dim/60 bg-lavender-dim/10 text-text'
                    : 'border-line bg-bg/40 text-text2 hover:border-line-strong hover:text-text',
                )}
              >
                <span className="block text-xs font-semibold">{item.label}</span>
                <span className="mt-0.5 block truncate text-[10px] text-text3">
                  {item.detail}
                </span>
              </button>
            )
          })}
        </div>
      </div>
    </section>
  )
}
