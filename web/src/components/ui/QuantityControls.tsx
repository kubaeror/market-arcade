import { Minus, Plus } from 'lucide-react'
import { type ReactNode, useEffect, useState } from 'react'

import { cn } from '../../lib/cn'
import { Button } from './Button'
import { Modal } from './Modal'

export interface QuantityStepperProps {
  value: number
  min?: number
  max: number
  onChange: (value: number) => void
  step?: number
  label?: string
  disabled?: boolean
  className?: string
  showSlider?: boolean
  quickMax?: boolean
  presets?: number[]
}

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) {
    return min
  }
  return Math.min(max, Math.max(min, Math.round(value)))
}

/** Quantity stepper with `−/+`, direct input, optional slider and quick presets. */
export function QuantityStepper({
  value,
  min = 1,
  max,
  onChange,
  step = 1,
  label = 'Quantity',
  disabled = false,
  className,
  showSlider = false,
  quickMax = true,
  presets = [],
}: QuantityStepperProps) {
  const [draft, setDraft] = useState(String(value))
  useEffect(() => {
    setDraft(String(value))
  }, [value])

  const commit = (next: number) => onChange(clamp(next, min, Math.max(min, max)))

  return (
    <div className={cn('space-y-2', className)}>
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          aria-label={`Decrease ${label.toLowerCase()}`}
          className="flex size-9 items-center justify-center rounded-control border border-line bg-raised text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
          disabled={disabled || value <= min}
          onClick={() => commit(value - step)}
        >
          <Minus className="size-3.5" />
        </button>
        <input
          type="text"
          inputMode="numeric"
          aria-label={label}
          value={draft}
          disabled={disabled}
          onChange={(event) => {
            const raw = event.target.value.replace(/[^\d]/g, '')
            setDraft(raw)
            if (raw !== '' && Number(raw) >= min && Number(raw) <= max) {
              onChange(Number(raw))
            }
          }}
          onBlur={() => {
            const parsed = Number(draft)
            const next = draft === '' || !Number.isFinite(parsed) ? value : clamp(parsed, min, max)
            commit(next)
            setDraft(String(next))
          }}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              event.currentTarget.blur()
            }
          }}
          className="num h-9 w-full min-w-0 rounded-control border border-line bg-bg px-2 text-center text-sm font-semibold text-text outline-none focus:border-purple/60"
        />
        <button
          type="button"
          aria-label={`Increase ${label.toLowerCase()}`}
          className="flex size-9 items-center justify-center rounded-control border border-line bg-raised text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
          disabled={disabled || value >= max}
          onClick={() => commit(value + step)}
        >
          <Plus className="size-3.5" />
        </button>
      </div>
      {showSlider && max > min && (
        <input
          type="range"
          min={min}
          max={max}
          step={step}
          value={value}
          disabled={disabled}
          aria-label={`${label} slider`}
          onChange={(event) => commit(Number(event.target.value))}
          className="w-full accent-purple"
        />
      )}
      {(quickMax || presets.length > 0) && (
        <div className="flex flex-wrap items-center gap-1.5">
          {presets.map((preset) => (
            <button
              key={preset}
              type="button"
              disabled={disabled || preset > max || preset < min}
              onClick={() => commit(preset)}
              className={cn(
                'num rounded-md border border-line px-2 py-0.5 text-[11px] transition-colors',
                value === preset
                  ? 'border-purple/55 bg-purple/15 text-lavender'
                  : 'bg-white/4 text-text2 hover:text-text',
              )}
            >
              {preset}
            </button>
          ))}
          {quickMax && (
            <button
              type="button"
              disabled={disabled || value === max}
              onClick={() => commit(max)}
              className="ml-auto rounded-md border border-purple/35 px-2 py-0.5 text-[11px] font-semibold text-lavender hover:bg-purple/15 disabled:opacity-40"
            >
              Max {max}
            </button>
          )}
        </div>
      )}
    </div>
  )
}

export interface QuantityModalProps {
  open: boolean
  onClose: () => void
  title: string
  description?: string
  value: number
  min?: number
  max: number
  onChange: (value: number) => void
  onConfirm: () => void
  confirmLabel: string
  confirmVariant?: 'primary' | 'market' | 'danger' | 'success'
  loading?: boolean
  disabled?: boolean
  children?: ReactNode
}

export function QuantityModal({
  open,
  onClose,
  title,
  description,
  value,
  min = 1,
  max,
  onChange,
  onConfirm,
  confirmLabel,
  confirmVariant = 'primary',
  loading = false,
  disabled = false,
  children,
}: QuantityModalProps) {
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={title}
      description={description}
      size="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={loading}>
            Cancel
          </Button>
          <Button
            variant={confirmVariant}
            onClick={onConfirm}
            loading={loading}
            disabled={disabled || value < min || value > max}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <QuantityStepper
          value={value}
          min={min}
          max={max}
          onChange={onChange}
          showSlider
          presets={[1, 5, 10].filter((preset) => preset >= min && preset <= max && preset !== value)}
        />
        {children}
      </div>
    </Modal>
  )
}
