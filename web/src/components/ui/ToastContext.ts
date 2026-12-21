import { createContext, useContext } from 'react'

export type ToastTone = 'success' | 'error' | 'info' | 'warning'

export interface ToastOptions {
  title?: string
  message: string
  tone?: ToastTone
  durationMs?: number
}

export interface ToastApi {
  push: (options: ToastOptions) => void
  success: (message: string, title?: string) => void
  error: (message: string, title?: string) => void
  info: (message: string, title?: string) => void
  warning: (message: string, title?: string) => void
}

export const ToastContext = createContext<ToastApi | null>(null)

export function useToast(): ToastApi {
  const context = useContext(ToastContext)
  if (!context) {
    // Safe no-op fallback so isolated component tests never crash.
    const noop = () => undefined
    return { push: noop, success: noop, error: noop, info: noop, warning: noop }
  }
  return context
}
