import { useId } from 'react'

import { cn } from '../../lib/cn'

export interface DonutSegment {
  label: string
  value: number
  color: string
}

export interface DonutChartProps {
  segments: DonutSegment[]
  centerLabel?: string
  centerValue?: string
  size?: number
  className?: string
}

/** Shared SVG donut chart for allocation/breakdown presentation. */
export function DonutChart({
  segments,
  centerLabel,
  centerValue,
  size = 180,
  className,
}: DonutChartProps) {
  const titleId = useId()
  const positive = segments.filter((segment) => segment.value > 0)
  const total = positive.reduce((sum, segment) => sum + segment.value, 0)
  const radius = 42
  const circumference = 2 * Math.PI * radius
  const arcs = positive.map((segment, index) => {
    const preceding = positive
      .slice(0, index)
      .reduce((sum, entry) => sum + entry.value, 0)
    return {
      segment,
      length: (segment.value / (total || 1)) * circumference,
      offset: (preceding / (total || 1)) * circumference,
    }
  })

  return (
    <div className={cn('flex flex-wrap items-center gap-4', className)}>
      <svg
        viewBox="0 0 120 120"
        style={{ width: size, height: size }}
        role="img"
        aria-labelledby={titleId}
        className="shrink-0"
      >
        <title id={titleId}>
          {centerLabel ? `${centerLabel} ${centerValue ?? ''}` : 'Allocation chart'}
        </title>
        <circle
          cx="60"
          cy="60"
          r={radius}
          fill="none"
          stroke="rgba(255,255,255,0.07)"
          strokeWidth="16"
        />
        {total > 0 &&
          arcs.map(({ segment, length, offset }) => (
            <circle
              key={segment.label}
              cx="60"
              cy="60"
              r={radius}
              fill="none"
              stroke={segment.color}
              strokeWidth="16"
              strokeDasharray={`${length} ${circumference - length}`}
              strokeDashoffset={-offset}
              transform="rotate(-90 60 60)"
            />
          ))}
        {(centerLabel || centerValue) && (
          <>
            {centerValue && (
              <text
                x="60"
                y="58"
                textAnchor="middle"
                fill="#ffffff"
                fontSize="11"
                fontWeight="700"
                fontFamily="JetBrains Mono Variable, monospace"
              >
                {centerValue}
              </text>
            )}
            {centerLabel && (
              <text
                x="60"
                y="72"
                textAnchor="middle"
                fill="#667085"
                fontSize="7"
                fontFamily="Space Grotesk Variable, sans-serif"
              >
                {centerLabel}
              </text>
            )}
          </>
        )}
      </svg>
      <ul className="min-w-[150px] flex-1 space-y-1.5 text-xs">
        {segments.map((segment) => {
          const share = total > 0 ? Math.round((segment.value / total) * 1000) / 10 : 0
          return (
            <li key={segment.label} className="flex items-center justify-between gap-3">
              <span className="flex min-w-0 items-center gap-2 text-text2">
                <span
                  className="size-2 shrink-0 rounded-full"
                  style={{ backgroundColor: segment.color }}
                  aria-hidden
                />
                <span className="truncate">{segment.label}</span>
              </span>
              <span className="num shrink-0 text-[11px] text-text3">{share.toFixed(1)}%</span>
            </li>
          )
        })}
      </ul>
    </div>
  )
}
