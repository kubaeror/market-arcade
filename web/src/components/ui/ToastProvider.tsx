import { type ReactNode, useCallback, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react'

import { cn } from '../../lib/cn'
import { ToastContext, type ToastApi, type ToastOptions, type ToastTone } from './ToastContext'

interface ToastEntry {
  id: number
  tone: ToastTone
  title?: string
  message: string
}

const TONE_STYLES: Record<ToastTone, string> = {
  success: 'border-profit/35 text-profit',
  error: 'border-loss/40 text-loss',
  info: 'border-info/35 text-info',
  warning: 'border-warn/40 text-warn',
}

const TONE_ICONS: Record<ToastTone, ReactNode> = {
  success: <CheckCircle2 className="size-4" />,
  error: <XCircle className="size-4" />,
  info: <Info className="size-4" />,
  warning: <AlertTriangle className="size-4" />,
}

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastEntry[]>([])
  const nextId = useRef(1)
  const timers = useRef(new Map<number, number>())

  const dismiss = useCallback((id: number) => {
    setToasts((current) => current.filter((toast) => toast.id !== id))
    const timer = timers.current.get(id)
    if (timer != null) {
      window.clearTimeout(timer)
      timers.current.delete(id)
    }
  }, [])

  const push = useCallback(
    ({ title, message, tone = 'info', durationMs = 4500 }: ToastOptions) => {
      const id = nextId.current++
      setToasts((current) => {
        const next = [...current, { id, tone, title, message }]
        return next.slice(-5)
      })
      const timer = window.setTimeout(() => dismiss(id), durationMs)
      timers.current.set(id, timer)
    },
    [dismiss],
  )

  const api = useMemo<ToastApi>(
    () => ({
      push,
      success: (message, title) => push({ message, title, tone: 'success' }),
      error: (message, title) => push({ message, title, tone: 'error', durationMs: 6500 }),
      info: (message, title) => push({ message, title, tone: 'info' }),
      warning: (message, title) => push({ message, title, tone: 'warning', durationMs: 5500 }),
    }),
    [push],
  )

  return (
    <ToastContext.Provider value={api}>
      {children}
      {typeof document !== 'undefined' &&
        createPortal(
          <div
            className="pointer-events-none fixed inset-x-3 bottom-3 z-[60] flex flex-col items-end gap-2 sm:inset-x-auto sm:right-5 sm:bottom-5"
            aria-live="polite"
            aria-atomic="false"
          >
            {toasts.map((toast) => (
              <div
                key={toast.id}
                role={toast.tone === 'error' ? 'alert' : 'status'}
                className={cn(
                  'pointer-events-auto flex w-full max-w-sm animate-slide-up items-start gap-3 rounded-card border bg-[#12171ff5] px-4 py-3 shadow-pop backdrop-blur',
                  TONE_STYLES[toast.tone],
                )}
              >
                <span className="mt-0.5 shrink-0">{TONE_ICONS[toast.tone]}</span>
                <div className="min-w-0 flex-1">
                  {toast.title && (
                    <p className="font-display text-xs font-semibold text-text">{toast.title}</p>
                  )}
                  <p className="text-xs leading-relaxed text-text2">{toast.message}</p>
                </div>
                <button
                  type="button"
                  aria-label="Dismiss notification"
                  onClick={() => dismiss(toast.id)}
                  className="shrink-0 rounded p-0.5 text-text3 hover:text-text"
                >
                  <X className="size-3.5" />
                </button>
              </div>
            ))}
          </div>,
          document.body,
        )}
    </ToastContext.Provider>
  )
}
