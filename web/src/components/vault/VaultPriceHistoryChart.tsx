import { useMemo, useState } from 'react'

import type { VaultPricePoint } from '../../api/types'
import { formatWorldTime } from '../../lib/format'
import { formatUsd } from '../../lib/format'
import { cn } from '../../lib/cn'

/**
 * Lightweight SVG chart of Vault price history: sale price, buyback quote and
 * FVM vs the simulated Steam reference line. Server-supplied points only.
 */
export function VaultPriceHistoryChart({
  history,
  referencePriceCents,
  fvmCents,
  className,
}: {
  history: VaultPricePoint[]
  referencePriceCents: number
  fvmCents: number
  className?: string
}) {
  const [hovered, setHovered] = useState<number | null>(null)
  const width = 720
  const height = 230
  const pad = { top: 16, right: 64, bottom: 26, left: 12 }
  const plotW = width - pad.left - pad.right
  const plotH = height - pad.top - pad.bottom

  const model = useMemo(() => {
    if (history.length === 0) {
      return null
    }
    const values: number[] = [referencePriceCents]
    for (const point of history) {
      values.push(point.sale_cents, point.fvm_cents)
      if (point.buyback_cents != null) values.push(point.buyback_cents)
    }
    let min = Math.min(...values)
    let max = Math.max(...values)
    if (min === max) {
      min = Math.max(0, min - 1)
      max += 1
    }
    const margin = (max - min) * 0.1
    min = Math.max(0, min - margin)
    max += margin
    const range = max - min || 1
    const step = history.length > 1 ? plotW / (history.length - 1) : 0
    const xFor = (index: number) =>
      history.length > 1 ? pad.left + index * step : pad.left + plotW / 2
    const yFor = (value: number) => pad.top + (1 - (value - min) / range) * plotH
    const path = (getter: (point: VaultPricePoint) => number | null): string => {
      let started = false
      const segments: string[] = []
      history.forEach((point, index) => {
        const value = getter(point)
        if (value == null) {
          return
        }
        const command = started ? 'L' : 'M'
        segments.push(`${command} ${xFor(index).toFixed(1)} ${yFor(value).toFixed(1)}`)
        started = true
      })
      return segments.join(' ')
    }
    return { min, max, xFor, yFor, path }
  }, [history, referencePriceCents, plotW, plotH, pad.left, pad.top])

  if (!model) {
    return (
      <div
        className={cn(
          'flex h-[230px] flex-col items-center justify-center rounded-card border border-dashed border-line text-xs text-text3',
          className,
        )}
      >
        No Vault price history points yet — points are sampled from world ticks and trades.
      </div>
    )
  }

  const { min, max, xFor, yFor, path } = model
  const refY = yFor(referencePriceCents)
  const last = history[history.length - 1]
  const hoveredPoint = hovered != null ? history[hovered] : null
  const salePath = path((point) => point.sale_cents)
  const buybackPath = path((point) => point.buyback_cents)
  const fvmPath = path((point) => point.fvm_cents)

  return (
    <div className={cn('space-y-2', className)}>
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="h-auto w-full"
        role="img"
        aria-label={`VAULT730 price history with ${history.length} points; latest sale ${formatUsd(last.sale_cents)}, buyback ${last.buyback_cents != null ? formatUsd(last.buyback_cents) : 'unavailable'}, Steam reference ${formatUsd(referencePriceCents)}`}
        onMouseLeave={() => setHovered(null)}
      >
        {Array.from({ length: 5 }).map((_, index) => {
          const ratio = index / 4
          const y = pad.top + ratio * plotH
          const price = max - ratio * (max - min)
          return (
            <g key={index}>
              <line
                x1={pad.left}
                x2={width - pad.right}
                y1={y}
                y2={y}
                stroke="rgba(255,255,255,0.06)"
                strokeWidth="1"
              />
              <text
                x={width - pad.right + 6}
                y={y + 3.5}
                fill="#adaabb"
                fontSize="10"
                fontFamily="Inter Variable, Inter, sans-serif"
              >
                {formatUsd(Math.round(price))}
              </text>
            </g>
          )
        })}

        <line
          x1={pad.left}
          x2={width - pad.right}
          y1={refY}
          y2={refY}
          stroke="#ccd2ff"
          strokeWidth="1"
          strokeDasharray="5 4"
          opacity="0.85"
        />
        <text
          x={pad.left + 4}
          y={Math.max(10, refY - 4)}
          fill="#ccd2ff"
          fontSize="9.5"
          fontFamily="Inter Variable, Inter, sans-serif"
        >
          Steam ref {formatUsd(referencePriceCents)}
        </text>

        <path d={fvmPath} fill="none" stroke="#adaabb" strokeWidth="1.3" strokeDasharray="3 4" opacity="0.75" />
        {buybackPath && (
          <path d={buybackPath} fill="none" stroke="#806cf5" strokeWidth="1.4" strokeDasharray="2 3" opacity="0.85" />
        )}
        <path d={salePath} fill="none" stroke="#b7a7ff" strokeWidth="2.1" strokeLinecap="round" />

        {history.map((point, index) => (
          <g key={`${point.at_ms}-${index}`} onMouseEnter={() => setHovered(index)} className="cursor-crosshair">
            <rect
              x={xFor(index) - 12}
              y={pad.top}
              width="24"
              height={plotH}
              fill={hovered === index ? 'rgba(255,255,255,0.055)' : 'transparent'}
            />
            <circle cx={xFor(index)} cy={yFor(point.sale_cents)} r={hovered === index ? 3.8 : 2.2} fill="#b7a7ff" />
            {point.buyback_cents != null && (
              <circle cx={xFor(index)} cy={yFor(point.buyback_cents)} r="1.7" fill="#806cf5" opacity="0.8" />
            )}
            <title>
              {`${formatWorldTime(point.at_ms)} · Sale ${formatUsd(point.sale_cents)} · Buyback ${point.buyback_cents != null ? formatUsd(point.buyback_cents) : '—'} · FVM ${formatUsd(point.fvm_cents)}${point.promo_id ? ` · Promo ${point.promo_id}` : ''}`}
            </title>
          </g>
        ))}

        <text
          x={pad.left}
          y={height - 7}
          fill="#adaabb"
          fontSize="10"
          fontFamily="Inter Variable, Inter, sans-serif"
        >
          {formatWorldTime(history[0].at_ms)}
        </text>
        <text
          x={width - pad.right}
          y={height - 7}
          textAnchor="end"
          fill="#adaabb"
          fontSize="10"
          fontFamily="Inter Variable, Inter, sans-serif"
        >
          {formatWorldTime(last.at_ms)}
        </text>
      </svg>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-text3">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-0.5 w-4 rounded bg-[#b7a7ff]" aria-hidden /> Vault sale
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-0.5 w-4 rounded bg-purple" aria-hidden /> Buyback
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-0.5 w-4 rounded bg-text2" aria-hidden /> FVM
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-0.5 w-4 rounded bg-lavender" aria-hidden /> Steam reference
        </span>
        {hoveredPoint ? (
          <span className="num ml-auto flex flex-wrap gap-x-3 text-text2">
            <span>{formatWorldTime(hoveredPoint.at_ms)}</span>
            <span>Sale {formatUsd(hoveredPoint.sale_cents)}</span>
            <span>
              Buyback{' '}
              {hoveredPoint.buyback_cents != null ? formatUsd(hoveredPoint.buyback_cents) : '—'}
            </span>
            <span>FVM {formatUsd(hoveredPoint.fvm_cents)}</span>
          </span>
        ) : (
          <span className="ml-auto num">
            Latest FVM <span className="text-text2">{formatUsd(fvmCents)}</span> · hover points
          </span>
        )}
      </div>
    </div>
  )
}
