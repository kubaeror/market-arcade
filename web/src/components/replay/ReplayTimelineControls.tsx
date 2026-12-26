import { Link } from 'react-router-dom'
import { ArrowRight, Clock3, Pause, Play, SkipBack, SkipForward } from 'lucide-react'

import type { TapeEntry } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatWorldTime } from '../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import type { ReplayEventOption, ReplaySnapshot, ReplaySpeed, ReplayState } from '../../lib/replay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { KIND_META } from './replayUi'

export function ReplayTimelineControls({
  selectedEvent,
  activeSku,
  state,
  snapshot,
  timelinePrints,
  onScrub,
  onTogglePlay,
  onSetSpeed,
  names,
}: {
  selectedEvent: ReplayEventOption
  activeSku: string | null
  state: ReplayState
  snapshot: ReplaySnapshot
  timelinePrints: TapeEntry[]
  onScrub: (cursorMs: number) => void
  onTogglePlay: () => void
  onSetSpeed: (speed: ReplaySpeed) => void
  names?: SkuNameSource
}) {
  const activeSkuName = activeSku ? resolveSkuName(activeSku, names) : null
  const selectedKind = KIND_META[selectedEvent.kind]
  const cursor = state.cursorMs ?? state.atMs ?? 0
  const windowStart = state.windowStartMs ?? cursor
  const windowEnd = state.windowEndMs ?? cursor
  const rangeSpan = Math.max(1, windowEnd - windowStart)

  return (
                <section className="panel-surface overflow-hidden">
                  <header className="flex flex-wrap items-start justify-between gap-3 border-b border-line px-4 py-3">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {selectedKind && <Badge tone={selectedKind.tone}>{selectedKind.label}</Badge>}
                        <Badge tone="neutral">Read-only replay</Badge>
                        {activeSku && (
                          <Link
                            to={`/market/${encodeURIComponent(activeSku)}`}
                            className="num text-[10px] text-lavender-dim hover:underline"
                          >
                            {activeSkuName}
                          </Link>
                        )}
                      </div>
                      <h2 className="mt-1.5 font-display text-base leading-snug font-semibold text-text">
                        {selectedEvent.label}
                      </h2>
                      <p className="mt-0.5 text-[11px] text-text3">
                        {selectedEvent.detail} · focus {formatWorldTime(selectedEvent.atMs)}
                      </p>
                    </div>
                    {activeSku && (
                      <Link
                        to={`/market/${encodeURIComponent(activeSku)}`}
                        className={buttonClasses('secondary', 'sm')}
                      >
                        Open live market <ArrowRight className="size-3.5" aria-hidden />
                      </Link>
                    )}
                  </header>
  
                  <div className="space-y-3 p-4">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5">
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => onScrub(cursor - Math.max(60_000, Math.round(rangeSpan / 12)))}
                          aria-label="Step backwards"
                          leftIcon={<SkipBack className="size-3.5" />}
                        >
                          Step back
                        </Button>
                        <Button
                          variant="primary"
                          size="sm"
                          onClick={onTogglePlay}
                          leftIcon={
                            state.playing ? (
                              <Pause className="size-3.5" aria-hidden />
                            ) : (
                              <Play className="size-3.5" aria-hidden />
                            )
                          }
                        >
                          {state.playing ? 'Pause' : 'Play'}
                        </Button>
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => onScrub(cursor + Math.max(60_000, Math.round(rangeSpan / 12)))}
                          aria-label="Step forwards"
                          rightIcon={<SkipForward className="size-3.5" />}
                        >
                          Step forward
                        </Button>
                      </div>
                      <div className="flex items-center gap-1.5">
                        <span className="text-[10px] tracking-wide text-text3 uppercase">Speed</span>
                        {([1, 2, 4] as const).map((speed) => (
                          <button
                            key={speed}
                            type="button"
                            aria-pressed={state.speed === speed}
                            onClick={() => onSetSpeed(speed)}
                            className={cn(
                              'h-7 rounded-lg border px-2.5 font-display text-[11px] font-semibold transition-colors',
                              state.speed === speed
                                ? 'border-lavender-dim/40 bg-lavender-dim/12 text-lavender-dim'
                                : 'border-line bg-white/4 text-text3 hover:text-text2',
                            )}
                          >
                            {speed}x
                          </button>
                        ))}
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => onScrub(selectedEvent.atMs)}
                          leftIcon={<Clock3 className="size-3.5" />}
                        >
                          Jump to event
                        </Button>
                      </div>
                    </div>
  
                    <div>
                      <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px]">
                        <span className="num font-semibold text-text">
                          Cursor: {formatWorldTime(cursor)}
                        </span>
                        <span className="num text-text3">
                          Window {formatWorldTime(windowStart)} → {formatWorldTime(windowEnd)}
                        </span>
                      </div>
                      <div className="relative pt-1">
                        {timelinePrints.length > 0 && (
                          <div
                            aria-hidden
                            className="pointer-events-none absolute inset-x-0 top-0 h-2"
                          >
                            {timelinePrints.slice(0, 200).map((entry) => {
                              if (entry.world_time_ms < windowStart || entry.world_time_ms > windowEnd) {
                                return null
                              }
                              const percent = ((entry.world_time_ms - windowStart) / rangeSpan) * 100
                              return (
                                <span
                                  key={entry.id}
                                  className={cn(
                                    'absolute top-0 h-1.5 w-0.5 -translate-x-1/2 rounded-full',
                                    entry.big_print ? 'bg-lavender' : 'bg-lavender-dim/50',
                                  )}
                                  style={{ left: `${percent}%` }}
                                />
                              )
                            })}
                          </div>
                        )}
                        <input
                          type="range"
                          min={windowStart}
                          max={Math.max(windowStart + 1, windowEnd)}
                          step={1_000}
                          value={Math.min(windowEnd, Math.max(windowStart, cursor))}
                          onChange={(event) => onScrub(Number(event.target.value))}
                          aria-label="Replay timeline scrubber"
                          className="w-full accent-lavender-dim"
                        />
                      </div>
                      <div className="mt-1 flex flex-wrap items-center justify-between gap-2 text-[10px] text-text3">
                        <span>
                          Lavender ticks = BIG PRINT · purple ticks = prints · cursor{' '}
                          {formatPercentBps(snapshot.progressBps, { signed: false, decimals: 1 })}
                        </span>
                        <span className="num">
                          {snapshot.prints.length} prints · {snapshot.headlines.length} headlines ·{' '}
                          {snapshot.orders.length} own orders · {snapshot.candles.length} candles
                        </span>
                      </div>
                    </div>
                  </div>
                </section>
  )
}
