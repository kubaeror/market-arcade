export function derivedRoiBps(netWorthCents: number, externalInflowsCents: number): number | null {
  if (externalInflowsCents <= 0) {
    return null
  }
  return Math.round(((netWorthCents - externalInflowsCents) * 10_000) / externalInflowsCents)
}

