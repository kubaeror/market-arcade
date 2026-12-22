import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { ArrowLeft, ArrowRight, Check, Compass, X } from 'lucide-react'

import { Button } from '../ui/Button'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useDialog } from '../ui/useDialog'

interface TourStep {
  id: string
  title: string
  body: string
  target: string | null
}

const STEPS: TourStep[] = [
  {
    id: 'welcome',
    title: 'Welcome to the desk',
    body: 'A quick tour of the six things you will use every session: balances, Instant Sell, the Trade/VAULT730 rail, search and your profile menu. You can skip now or replay this tour from the profile menu.',
    target: null,
  },
  {
    id: 'balances',
    title: 'Two separate balances',
    body: 'Market Balance settles the order book; Vault Balance settles VAULT730, lots and house services. Funds move between platforms only through trades.',
    target: '[data-tour="balances"]',
  },
  {
    id: 'instant-sell',
    title: 'Instant Sell & Trade',
    body: 'Use the mint Instant Sell button to cash out eligible items fast, or open Trade for 1:1 partner offers across the partner books.',
    target: '[data-tour="instant-sell"]',
  },
  {
    id: 'rail',
    title: 'Category rail',
    body: 'Jump between categories on Market, VAULT730 and Trade. The rail stays pinned under the top bar so you can switch without losing your place.',
    target: '[data-tour="category-rail"]',
  },
  {
    id: 'search',
    title: 'Search and command palette',
    body: 'Press Ctrl/⌘ K to search skins, cases, contacts and pages, jump to recent items and open the shortcuts cheat-sheet.',
    target: '[data-tour="search"]',
  },
  {
    id: 'profile',
    title: 'Profile, streaks and alerts',
    body: 'Your profile menu holds the Offline Report, streak, onboarding replay and session controls. Watchlist alerts and price targets arrive in the notification inbox.',
    target: '[data-tour="profile-menu"]',
  },
]

interface Rect {
  top: number
  left: number
  width: number
  height: number
}

function useTargetRect(selector: string | null, open: boolean): Rect | null {
  const active = open && selector ? selector : null
  const [measured, setMeasured] = useState<{ selector: string; rect: Rect | null } | null>(null)
  useEffect(() => {
    if (!active) {
      return
    }
    const measure = () => {
      const element = document.querySelector<HTMLElement>(active)
      if (!element) {
        setMeasured({ selector: active, rect: null })
        return
      }
      const bounds = element.getBoundingClientRect()
      const visible =
        bounds.width > 0 &&
        bounds.height > 0 &&
        bounds.top >= 0 &&
        bounds.left >= 0 &&
        bounds.bottom <= window.innerHeight &&
        bounds.right <= window.innerWidth
      if (!visible) {
        setMeasured({ selector: active, rect: null })
        return
      }
      setMeasured({
        selector: active,
        rect: { top: bounds.top, left: bounds.left, width: bounds.width, height: bounds.height },
      })
    }
    measure()
    window.addEventListener('resize', measure)
    window.addEventListener('scroll', measure, true)
    return () => {
      window.removeEventListener('resize', measure)
      window.removeEventListener('scroll', measure, true)
    }
  }, [active])
  return active && measured?.selector === active ? measured.rect : null
}

/**
 * Guided first-steps tour: dismissible/replayable, keyboard accessible and
 * reduced-motion friendly (no animated spotlight transitions).
 */
export function FirstStepsTour({
  open,
  onClose,
}: {
  open: boolean
  onClose: () => void
}) {
  const [index, setIndex] = useState(0)
  const panelRef = useRef<HTMLDivElement>(null)
  useDialog(open, onClose, panelRef)
  useResetOnChange(open, () => {
    if (open) {
      setIndex(0)
    }
  })
  const step = STEPS[Math.min(index, STEPS.length - 1)]
  const rect = useTargetRect(step.target, open)

  const cardPosition = useMemo(() => {
    if (typeof window === 'undefined' || !rect) {
      return { left: '50%', top: '50%', transform: 'translate(-50%, -50%)' }
    }
    const cardWidth = Math.min(360, window.innerWidth - 24)
    const belowTop = rect.top + rect.height + 14
    const placeBelow = belowTop + 240 < window.innerHeight
    const rawTop = placeBelow ? belowTop : Math.max(12, rect.top - 230)
    const maxTop = Math.max(12, window.innerHeight - 320)
    const top = Math.min(Math.max(12, rawTop), maxTop)
    const left = Math.min(
      Math.max(12, rect.left + rect.width / 2 - cardWidth / 2),
      Math.max(12, window.innerWidth - cardWidth - 12),
    )
    return {
      left: `${left}px`,
      top: `${top}px`,
      transform: 'none',
      width: `${cardWidth}px`,
    }
  }, [rect])

  if (!open) {
    return null
  }

  const isLast = index === STEPS.length - 1
  const finish = () => onClose()
  const next = () => {
    if (isLast) {
      finish()
    } else {
      setIndex((value) => Math.min(STEPS.length - 1, value + 1))
    }
  }

  return createPortal(
    <div className="fixed inset-0 z-[60]" role="presentation">
      <div
        className="absolute inset-0 bg-black/65"
        aria-hidden
        onClick={finish}
      />
      {rect && (
        <div
          aria-hidden
          className="pointer-events-none fixed rounded-lg ring-2 ring-lavender-dim/90 ring-offset-2 ring-offset-black/40"
          style={{
            top: rect.top - 4,
            left: rect.left - 4,
            width: rect.width + 8,
            height: rect.height + 8,
          }}
        />
      )}
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={`First steps tour: ${step.title}`}
        tabIndex={-1}
        data-testid="first-steps-tour"
        className="fixed z-[61] max-h-[80vh] overflow-y-auto rounded-panel border border-line-strong bg-surface p-4 shadow-pop outline-none"
        style={cardPosition}
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2">
            <span className="flex size-8 items-center justify-center rounded-full border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim">
              <Compass className="size-4" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender-dim/80">
                Tour {index + 1} of {STEPS.length}
              </p>
              <h2 className="font-display text-sm font-semibold text-text">{step.title}</h2>
            </div>
          </div>
          <button
            type="button"
            onClick={finish}
            aria-label="Close tour"
            className="rounded-full p-1 text-text3 transition-colors hover:bg-white/5 hover:text-text"
          >
            <X className="size-4" aria-hidden />
          </button>
        </div>
        <p className="mt-3 text-xs leading-relaxed text-text2">{step.body}</p>
        {step.target && !rect && (
          <p className="mt-2 rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[10px] leading-relaxed text-text3">
            This control is not visible at your current layout width; the step still explains where
            to find it on wider screens or in the navigation menu.
          </p>
        )}
        <div className="mt-3 flex items-center gap-1.5" aria-label="Tour progress">
          {STEPS.map((entry, entryIndex) => (
            <span
              key={entry.id}
              aria-hidden
              className={`h-1.5 flex-1 rounded-full ${
                entryIndex <= index ? 'bg-lavender-dim' : 'bg-white/10'
              }`}
            />
          ))}
        </div>
        <div className="mt-4 flex items-center justify-between gap-2">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => setIndex((value) => Math.max(0, value - 1))}
            disabled={index === 0}
            leftIcon={<ArrowLeft className="size-3.5" aria-hidden />}
          >
            Back
          </Button>
          <div className="flex items-center gap-1.5">
            <Button type="button" variant="ghost" size="sm" onClick={finish}>
              Skip tour
            </Button>
            <Button
              type="button"
              variant="primary"
              size="sm"
              onClick={next}
              rightIcon={
                isLast ? (
                  <Check className="size-3.5" aria-hidden />
                ) : (
                  <ArrowRight className="size-3.5" aria-hidden />
                )
              }
            >
              {isLast ? 'Finish tour' : 'Next'}
            </Button>
          </div>
        </div>
      </div>
    </div>,
    document.body,
  )
}
