import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

import { cn } from '../../lib/cn'
import { buttonClasses, type ButtonSize, type ButtonVariant } from './buttonClasses'

interface ButtonLinkBaseProps {
  variant?: ButtonVariant
  size?: ButtonSize
  fullWidth?: boolean
  leftIcon?: ReactNode
  rightIcon?: ReactNode
  className?: string
  children: ReactNode
  'aria-label'?: string
  title?: string
  target?: string
  rel?: string
  onClick?: () => void
}

export type ButtonLinkProps = ButtonLinkBaseProps &
  ({ to: string; href?: never } | { href: string; to?: never })

/** Shared router/anchor link styled with the Button contract. */
export function ButtonLink({
  to,
  href,
  variant = 'primary',
  size = 'md',
  fullWidth = false,
  leftIcon,
  rightIcon,
  className,
  children,
  ...rest
}: ButtonLinkProps) {
  const classes = cn(buttonClasses(variant, size), fullWidth && 'w-full', className)
  if (to != null) {
    return (
      <Link to={to} className={classes} {...rest}>
        {leftIcon}
        {children}
        {rightIcon}
      </Link>
    )
  }
  return (
    <a href={href} className={classes} {...rest}>
      {leftIcon}
      {children}
      {rightIcon}
    </a>
  )
}
