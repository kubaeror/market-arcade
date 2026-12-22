import type { CheckoutPreviewResponse } from '../../api/types'

export function conflictConfirmable(preview: CheckoutPreviewResponse | null): boolean {
  if (!preview) {
    return false
  }
  if (!preview.all_available) {
    return false
  }
  return preview.lines.every((line) => line.valid && line.available >= line.qty)
}

