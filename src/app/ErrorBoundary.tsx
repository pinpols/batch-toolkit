import { Component, type ErrorInfo, type ReactNode } from 'react'
import { AlertTriangle } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'

export interface ErrorBoundaryProps {
  children: ReactNode
  onError?: (error: Error) => void
  resetKey?: string
  moduleTitle?: string
}

interface ErrorBoundaryState {
  error: Error | null
}

/** 面板级错误边界：隔离渲染异常并交由 App 顶部状态条上报，避免单模块拖垮整个工作台。 */
export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error }
  }

  componentDidCatch(error: Error, _info: ErrorInfo) {
    this.props.onError?.(error)
  }

  componentDidUpdate(prevProps: ErrorBoundaryProps) {
    if (this.state.error && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ error: null })
    }
  }

  private handleRetry = () => {
    this.setState({ error: null })
  }

  render() {
    if (this.state.error) {
      return (
        <section
          role="alert"
          className="flex flex-col items-start gap-3 rounded-xl border border-[var(--destructive)]/35 bg-[var(--destructive)]/8 p-4 text-xs text-[var(--foreground)]"
        >
          <div className="flex items-center gap-2 font-medium text-[var(--destructive)]">
            <AlertTriangle className="h-4 w-4" />
            <span>{this.props.moduleTitle || '当前面板'}渲染异常</span>
          </div>
          <p className="text-[var(--muted-foreground)]">
            {this.state.error.message || String(this.state.error)}
          </p>
          <UiButton size="sm" variant="secondary" onClick={this.handleRetry}>
            重试渲染
          </UiButton>
        </section>
      )
    }
    return this.props.children
  }
}
