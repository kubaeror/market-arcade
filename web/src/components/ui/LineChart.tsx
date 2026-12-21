import { useId, useMemo, useState } from 'react'

import { cn } from '../../lib/cn'

export interface LineChartPoint {
  t: number
  v: number
}

export interface LineChartProps {
  data: LineChartPoint[]
  height?: number
  color?: 'lavender' | 'purple' | 'profit' | 'loss'
  formatValue?: (value: number) => string
  formatTime?: (t: number) => string
  ariaLabel?: string
  markerT?: number | null
  emptyLabel?: string
  className?: string
  minValue?: number
  maxValue?: number
}

const COLORS: Record<NonNullable<LineChartProps['color']>, string> = {
  lavender: '#ccd2ff',
  purple: '#806cf5',
  profit: '#26ff85',
  loss: '#f05f75',
}

/** Shared responsive SVG line chart (predictions, market pulse, series). */
export function LineChart({
  data,
  height = 200,
  color = 'lavender',
  formatValue = (value) => value.toLocaleString('en-US'),
  formatTime = (t) => new Date(t).toISOString().slice(11, 16),
  ariaLabel,
  markerT,
  emptyLabel = 'No history yet',
  className,
  minValue,
  maxValue,
}: LineChartProps) {
  const gradientId = useId()
  const [hover, setHover] = useState<number | null>(null)
  const width = 720
  const pad = { top: 14, right: 54, bottom: 24, left: 10 }
  const plotW = width - pad.left - pad.right
  const plotH = height - pad.top - pad.bottom

  const model = useMemo(() => {
    if (data.length === 0) {
      return null
    }
    const vs = data.map((point) => point.v)
    let min = minValue ?? Math.min(...vs)
    let max = maxValue ?? Math.max(...vs)
    if (min === max) {
      min -= 1
      max += 1
    }
    const range = max - min || 1
    const firstT = data[0].t
    const lastT = data[data.length - 1].t
    const spanT = lastT - firstT || 1
    const points = data.map((point, index) => {
      const x =
        data.length === 1
          ? pad.left + plotW / 2
          : pad.left + ((point.t - firstT) / spanT) * plotW
      const y = pad.top + (1 - (point.v - min) / range) * plotH
      return { x, y, index, point }
    })
    const polyline = points.map((p) => `${p.x.toFixed(2)},${p.y.toFixed(2)}`).join(' ')
    const area = `${points[0].x.toFixed(2)},${(pad.top + plotH).toFixed(2)} ${polyline} ${points[points.length - 1].x.toFixed(2)},${(pad.top + plotH).toFixed(2)}`
    let markerX: number | null = null
    if (markerT != null) {
      const clamped = Math.min(lastT, Math.max(firstT, markerT))
      markerX = pad.left + ((clamped - firstT) / spanT) * plotW
    }
    return { min, max, points, polyline, area, markerX, firstT, lastT }
  }, [data, minValue, maxValue, plotH, plotW, pad.left, pad.top, markerT])

  if (!model) {
    return (
      <div
        className={cn(
          'flex flex-col items-center justify-center rounded-card border border-dashed border-line text-xs text-text3',
          className,
        )}
        style={{ height }}
      >
        {emptyLabel}
      </div>
    )
  }

  const stroke = COLORS[color]
  const last = model.points[model.points.length - 1]
  const hovered = hover != null ? model.points[hover] : null
  const gridLines = 4

  return (
    <div className={cn('relative', className)}>
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="h-auto w-full touch-none"
        role="img"
        aria-label={
          ariaLabel ??
          `Line chart with ${data.length} points, latest ${formatValue(last.point.v)}`
        }
        onMouseLeave={() => setHover(null)}
        onMouseMove={(event) => {
          const rect = event.currentTarget.getBoundingClientRect()
          const x = ((event.clientX - rect.left) / rect.width) * width
          let nearest = 0
          let best = Number.POSITIVE_INFINITY
          for (const point of model.points) {
            const distance = Math.abs(point.x - x)
            if (distance < best) {
              best = distance
              nearest = point.index
            }
          }
          setHover(nearest)
        }}
      >
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={stroke} stopOpacity="0.26" />
            <stop offset="100%" stopColor={stroke} stopOpacity="0" />
          </linearGradient>
        </defs>
        {Array.from({ length: gridLines + 1 }).map((_, index) => {
          const ratio = index / gridLines
          const y = pad.top + ratio * plotH
          const value = model.max - ratio * (model.max - model.min)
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
                {formatValue(value)}
              </text>
            </g>
          )
        })}
        <polygon points={model.area} fill={`url(#${gradientId})`} />
        <polyline
          points={model.polyline}
          fill="none"
          stroke={stroke}
          strokeWidth="1.8"
          strokeLinejoin="round"
          strokeLinecap="round"
        />
        {model.markerX != null && (
          <line
            x1={model.markerX}
            x2={model.markerX}
            y1={pad.top}
            y2={pad.top + plotH}
            stroke="#806cf5"
            strokeWidth="1"
            strokeDasharray="4 4"
          />
        )}
        <circle cx={last.x} cy={last.y} r="2.6" fill={stroke} />
        {hovered && (
          <g>
            <line
              x1={hovered.x}
              x2={hovered.x}
              y1={pad.top}
              y2={pad.top + plotH}
              stroke="rgba(255,255,255,0.25)"
              strokeWidth="1"
            />
            <circle cx={hovered.x} cy={hovered.y} r="3" fill={stroke} stroke="#100f14" />
          </g>
        )}
        <text
          x={pad.left}
          y={height - 7}
          fill="#adaabb"
          fontSize="10"
          fontFamily="Inter Variable, Inter, sans-serif"
        >
          {formatTime(model.firstT)}
        </text>
        <text
          x={width - pad.right}
          y={height - 7}
          fill="#adaabb"
          fontSize="10"
          textAnchor="end"
          fontFamily="Inter Variable, Inter, sans-serif"
        >
          {formatTime(model.lastT)}
        </text>
      </svg>
      <div className="mt-1 flex flex-wrap items-center justify-between gap-2 text-[11px] text-text3">
        {hovered ? (
          <span className="num text-text2">
            {formatTime(hovered.point.t)} · {formatValue(hovered.point.v)}
          </span>
        ) : (
          <span>Hover the chart for point values</span>
        )}
        <span className="num text-text2">Latest {formatValue(last.point.v)}</span>
      </div>
    </div>
  )
}
