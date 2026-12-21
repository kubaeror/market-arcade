import { useMemo, useState } from 'react'

import type { Candle } from '../../api/types'
import { formatClock, formatUsd } from '../../lib/format'
import { cn } from '../../lib/cn'

export interface CandleChartProps {
  candles: Candle[]
  referencePriceCents: number
  height?: number
  className?: string
}

/**
 * Custom SVG candlestick chart with volume histogram and dashed Steam
 * reference line. Pure presentation; data is server-aggregated OHLCV.
 */
export function CandleChart({
  candles,
  referencePriceCents,
  height = 300,
  className,
}: CandleChartProps) {
  const [hovered, setHovered] = useState<number | null>(null)
  const width = 760
  const padding = { top: 16, right: 58, bottom: 26, left: 10 }
  const plotW = width - padding.left - padding.right
  const plotH = height - padding.top - padding.bottom
  const volH = Math.round(plotH * 0.18)
  const priceH = plotH - volH - 8

  const model = useMemo(() => {
    if (candles.length === 0) {
      return null
    }
    const lows = candles.map((candle) => candle.low_cents)
    const highs = candles.map((candle) => candle.high_cents)
    let min = Math.min(...lows, referencePriceCents)
    let max = Math.max(...highs, referencePriceCents)
    if (min === max) {
      min -= 1
      max += 1
    }
    const margin = (max - min) * 0.08
    min = Math.max(0, min - margin)
    max += margin
    const range = max - min || 1
    const maxVolume = Math.max(1, ...candles.map((candle) => candle.volume_qty))
    const step = plotW / candles.length
    const bodyW = Math.max(2, Math.min(11, step * 0.64))
    const yFor = (price: number) => padding.top + (1 - (price - min) / range) * priceH
    return { min, max, maxVolume, step, bodyW, yFor }
  }, [candles, referencePriceCents, plotW, priceH, padding.top])

  if (!model) {
    return (
      <div
        className={cn(
          'flex h-[240px] flex-col items-center justify-center rounded-card border border-dashed border-line text-xs text-text3',
          className,
        )}
      >
        No candles yet — the first trades will print the chart.
      </div>
    )
  }

  const { min, max, maxVolume, step, bodyW, yFor } = model
  const refY = yFor(referencePriceCents)
  const gridLines = 4
  const hoveredCandle = hovered != null ? candles[hovered] : null
  const lastClose = candles[candles.length - 1].close_cents
  const up = lastClose >= candles[0].open_cents

  return (
    <div className={cn('relative', className)}>
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="h-auto w-full"
        role="img"
        aria-label={`Candlestick chart with ${candles.length} candles, last price ${formatUsd(lastClose)}, reference ${formatUsd(referencePriceCents)}`}
        onMouseLeave={() => setHovered(null)}
      >
        {Array.from({ length: gridLines + 1 }).map((_, index) => {
          const ratio = index / gridLines
          const y = padding.top + ratio * priceH
          const price = max - ratio * (max - min)
          return (
            <g key={index}>
              <line
                x1={padding.left}
                x2={width - padding.right}
                y1={y}
                y2={y}
                stroke="rgba(255,255,255,0.06)"
                strokeWidth="1"
              />
              <text
                x={width - padding.right + 6}
                y={y + 3.5}
                fill="#667085"
                fontSize="10"
                fontFamily="JetBrains Mono Variable, monospace"
              >
                {formatUsd(Math.round(price))}
              </text>
            </g>
          )
        })}

        <line
          x1={padding.left}
          x2={width - padding.right}
          y1={refY}
          y2={refY}
          stroke="#ccd2ff"
          strokeWidth="1"
          strokeDasharray="5 4"
          opacity="0.8"
        />
        <text
          x={padding.left + 4}
          y={Math.max(10, refY - 4)}
          fill="#ccd2ff"
          fontSize="9.5"
          fontFamily="JetBrains Mono Variable, monospace"
        >
          Steam ref {formatUsd(referencePriceCents)}
        </text>

        {candles.map((candle, index) => {
          const x = padding.left + index * step + step / 2
          const isUp = candle.close_cents >= candle.open_cents
          const color = isUp ? '#26ff85' : '#f05f75'
          const openY = yFor(candle.open_cents)
          const closeY = yFor(candle.close_cents)
          const highY = yFor(candle.high_cents)
          const lowY = yFor(candle.low_cents)
          const bodyTop = Math.min(openY, closeY)
          const bodyHeight = Math.max(1.5, Math.abs(openY - closeY))
          const volHeight = (candle.volume_qty / maxVolume) * volH
          const volY = padding.top + plotH - volHeight
          const hoveredIndex = hovered === index
          return (
            <g
              key={candle.tick}
              onMouseEnter={() => setHovered(index)}
              className="cursor-crosshair"
            >
              {hoveredIndex && (
                <rect
                  x={padding.left + index * step}
                  y={padding.top}
                  width={step}
                  height={plotH}
                  fill="rgba(255,255,255,0.045)"
                />
              )}
              <line
                x1={x}
                x2={x}
                y1={highY}
                y2={lowY}
                stroke={color}
                strokeWidth="1.1"
              />
              <rect
                x={x - bodyW / 2}
                y={bodyTop}
                width={bodyW}
                height={bodyHeight}
                fill={isUp ? 'rgba(61,220,151,0.28)' : 'rgba(255,107,107,0.32)'}
                stroke={color}
                strokeWidth="1"
                rx="0.6"
              />
              {candle.volume_qty > 0 && (
                <rect
                  x={x - bodyW / 2}
                  y={volY}
                  width={bodyW}
                  height={Math.max(1, volHeight)}
                  fill={color}
                  opacity="0.24"
                  rx="0.6"
                />
              )}
              <title>
                {`${formatClock(candle.start_ms)} · O ${formatUsd(candle.open_cents)} H ${formatUsd(candle.high_cents)} L ${formatUsd(candle.low_cents)} C ${formatUsd(candle.close_cents)} · Vol ${candle.volume_qty}`}
              </title>
            </g>
          )
        })}

        <text
          x={padding.left}
          y={height - 7}
          fill="#667085"
          fontSize="10"
          fontFamily="JetBrains Mono Variable, monospace"
        >
          {formatClock(candles[0].start_ms)}
        </text>
        <text
          x={width - padding.right}
          y={height - 7}
          fill="#667085"
          fontSize="10"
          textAnchor="end"
          fontFamily="JetBrains Mono Variable, monospace"
        >
          {formatClock(candles[candles.length - 1].start_ms)}
        </text>
      </svg>

      <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[11px] text-text3">
        <span className="inline-flex items-center gap-1.5">
          <span
            className={cn('size-2 rounded-full', up ? 'bg-profit' : 'bg-loss')}
            aria-hidden
          />
          Last close <span className="num text-text2">{formatUsd(lastClose)}</span>
        </span>
        {hoveredCandle ? (
          <span className="num flex flex-wrap gap-x-3 gap-y-0.5 text-text2">
            <span>{formatClock(hoveredCandle.start_ms)}</span>
            <span>O {formatUsd(hoveredCandle.open_cents)}</span>
            <span>H {formatUsd(hoveredCandle.high_cents)}</span>
            <span>L {formatUsd(hoveredCandle.low_cents)}</span>
            <span>C {formatUsd(hoveredCandle.close_cents)}</span>
            <span>Vol {hoveredCandle.volume_qty}</span>
          </span>
        ) : (
          <span>Reference line · hover candles for OHLCV</span>
        )}
      </div>
    </div>
  )
}
