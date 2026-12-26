import { Badge } from '../ui/Badge'
import { PROMO_PRINT_TITLE, printIsPromo, printSideTag } from '../../lib/prints'

export interface PrintTagsProps {
  side?: string | null
  relatedIds?: readonly string[] | null
  className?: string
}

/** Compact BUY/SELL/TRADE and PROMO badges for a public print row. */
export function PrintTags({ side, relatedIds, className }: PrintTagsProps) {
  const tag = printSideTag(side)
  return (
    <span
      className={['inline-flex flex-wrap items-center gap-1', className]
        .filter(Boolean)
        .join(' ')}
      data-testid="print-tags"
    >
      <Badge
        tone={tag.tone}
        className="px-1.5 py-0 text-micro"
        data-testid="print-side-badge"
      >
        {tag.label}
      </Badge>
      {printIsPromo(relatedIds) && (
        <Badge
          tone="lavender"
          className="px-1.5 py-0 text-micro font-bold"
          title={PROMO_PRINT_TITLE}
          data-testid="print-promo-badge"
        >
          PROMO
        </Badge>
      )}
    </span>
  )
}
