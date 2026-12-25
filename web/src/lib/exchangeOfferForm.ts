import type { ExchangeOfferStatus } from '../api/types'

/** Offer toast copy helpers for the Exchange trade builder. */
export { parseTopupInput } from './trade'

export function statusToast(status: ExchangeOfferStatus): {
  tone: 'success' | 'info' | 'warning'
  title: string
  message: string
} {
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
