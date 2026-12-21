import { useId } from 'react'

import { cn } from '../../lib/cn'

export interface SparklineProps {
  data: number[]
  width?: number
  height?: number
  positive?: boolean
  className?: string
  strokeWidth?: number
  ariaLabel?: string
}

/** Lightweight custom SVG sparkline with soft area fill. */
export function Sparkline({
  data,
  width = 120,
  height = 36,
  positive,
  className,
  strokeWidth = 1.6,
  ariaLabel,
}: SparklineProps) {
  const gradientId = useId()
  if (!data || data.length < 2) {
    return (
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className={cn('h-auto w-full text-text3/40', className)}
        role="img"
        aria-label={ariaLabel ?? 'No price history yet'}
      >
        <line
          x1="0"
          y1={height / 2}
          x2={width}
          y2={height / 2}
          stroke="currentColor"
          strokeDasharray="3 3"
          strokeWidth="1"
        />
      </svg>
    )
  }
  const min = Math.min(...data)
  const max = Math.max(...data)
  const range = max - min || 1
  const padding = 2
  const innerW = width - padding * 2
  const innerH = height - padding * 2
  const points = data.map((value, index) => {
    const x = padding + (index / (data.length - 1)) * innerW
    const y = padding + (1 - (value - min) / range) * innerH
    return { x, y }
  })
  const isUp = positive ?? data[data.length - 1] >= data[0]
  const color = isUp ? '#26ff85' : '#f05f75'
  const line = points.map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`).join(' ')
  const area = `${padding},${height - padding} ${line} ${width - padding},${height - padding}`
  const last = points[points.length - 1]

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className={cn('h-auto w-full overflow-visible', className)}
      role="img"
      aria-label={
        ariaLabel ??
        `Price trend ${isUp ? 'up' : 'down'} from ${data[0]} to ${data[data.length - 1]} cents`
      }
    >
      <defs>
        <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.28" />
          <stop offset="100%" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>
      <polygon points={area} fill={`url(#${gradientId})`} />
      <polyline
        points={line}
        fill="none"
        stroke={color}
        strokeWidth={strokeWidth}
        strokeLinejoin="round"
        strokeLinecap="round"
      />
      <circle cx={last.x} cy={last.y} r="2.1" fill={color} />
    </svg>
  )
}
