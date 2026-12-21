import type { ExchangeOfferStatus } from '../api/types'
import { parseUsdToCents } from './format'

/** Form parsing + toast copy helpers for the Exchange trade builder. */
export function parseTopupInput(raw: string): { cents: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { cents: 0, error: null }
  }
  if (/^\$?0+(\.0{1,2})?$/.test(trimmed.replace(/[,\s]/g, ''))) {
    return { cents: 0, error: null }
  }
  const cents = parseUsdToCents(trimmed)
  if (cents == null) {
    return { cents: null, error: 'Enter a USD amount like 12.50' }
  }
  return { cents, error: null }
}

export function statusToast(status: ExchangeOfferStatus): { tone: 'success' | 'info' | 'warning'; title: string; message: string } {
  switch (status) {
    case 'accepted':
      return {
        tone: 'success',
        title: 'Trade accepted',
        message: 'The offer settled immediately — items and Vault top-ups moved atomically.',
      }
    case 'countered':
      return {
        tone: 'warning',
        title: 'Partner countered',
        message: 'Open the offer in your inbox to review the requested top-up.',
      }
    case 'declined':
      return {
        tone: 'warning',
        title: 'Offer declined',
        message: 'The partner declined these terms. Adjust the offer and try again.',
      }
    default:
      return {
        tone: 'info',
        title: 'Offer sent',
        message: 'Waiting in the other profile’s inbox for manual acceptance.',
      }
  }
}

