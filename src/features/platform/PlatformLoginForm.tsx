import { ArrowLeft, Cloud, ShieldCheck } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'

export interface PlatformLoginFormProps {
  submitting: boolean
  hasSavedPassword: boolean
  mfaChallengeId: string | null
  mfaUsername: string | null
  baseUrl: string
  username: string
  password: string
  rememberPassword: boolean
  mfaCode: string
  trustDevice: boolean
  onBaseUrlChange: (value: string) => void
  onUsernameChange: (value: string) => void
  onPasswordChange: (value: string) => void
  onRememberPasswordChange: (value: boolean) => void
  onMfaCodeChange: (value: string) => void
  onTrustDeviceChange: (value: boolean) => void
  onSubmit: () => void
  onSubmitMfa: () => void
  onCancelMfa: () => void
  onClearSaved: () => void
  onRememberChange: () => void
}

export function PlatformLoginForm({
  submitting,
  hasSavedPassword,
  mfaChallengeId,
  mfaUsername,
  baseUrl,
  username,
  password,
  rememberPassword,
  mfaCode,
  trustDevice,
  onBaseUrlChange,
  onUsernameChange,
  onPasswordChange,
  onRememberPasswordChange,
  onMfaCodeChange,
  onTrustDeviceChange,
  onSubmit,
  onSubmitMfa,
  onCancelMfa,
  onClearSaved,
  onRememberChange,
}: PlatformLoginFormProps) {
  if (mfaChallengeId) {
    return (
      <div className="flex flex-col gap-3.5 p-4 text-xs">
        <div className="flex items-start gap-2.5 rounded-xl border border-[var(--primary)]/25 bg-[var(--primary)]/8 px-3 py-2.5 text-[11px] leading-relaxed text-[var(--foreground)]">
          <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-[var(--primary)]" />
          <div>
            账号 <span className="font-mono font-semibold">{mfaUsername || username}</span>
            已启用多因素认证，请输入身份验证器中的 6 位动态验证码，或输入一次性恢复码完成登录。
          </div>
        </div>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] font-medium text-[var(--muted-foreground)]">
            动态验证码 / 恢复码
          </span>
          <input
            value={mfaCode}
            onChange={(event) => onMfaCodeChange(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') onSubmitMfa()
            }}
            type="text"
            inputMode="text"
            autoComplete="one-time-code"
            maxLength={32}
            placeholder="6 位数字动态码，或恢复码"
            className="ot-input font-mono tracking-widest"
          />
        </label>

        <div className="flex items-center justify-between gap-3 pt-1">
          <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-[var(--muted-foreground)] select-none">
            <input
              checked={trustDevice}
              onChange={(event) => onTrustDeviceChange(event.target.checked)}
              type="checkbox"
              className="rounded"
            />
            <span>信任此设备（免重复验证，存入钥匙串）</span>
          </label>
          <div className="flex items-center gap-2">
            <UiButton size="sm" variant="ghost" disabled={submitting} onClick={onCancelMfa}>
              <ArrowLeft className="h-3.5 w-3.5" /> 返回
            </UiButton>
            <UiButton variant="primary" disabled={submitting} onClick={onSubmitMfa}>
              <ShieldCheck className="h-3.5 w-3.5" /> {submitting ? '验证中…' : '完成验证'}
            </UiButton>
          </div>
        </div>
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-3.5 p-4 text-xs">
      <p className="text-[11px] text-[var(--muted-foreground)]">
        连接后可同步平台模板、直传文件与拉取错误行；断开后恢复纯离线。
      </p>
      <div className="grid gap-3">
        <label className="flex flex-col gap-1">
          <span className="text-[11px] font-medium text-[var(--muted-foreground)]">平台地址</span>
          <input
            value={baseUrl}
            onChange={(event) => onBaseUrlChange(event.target.value)}
            type="text"
            placeholder="http://localhost:18080"
            className="ot-input font-mono"
          />
        </label>
        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[var(--muted-foreground)]">账号</span>
            <input
              value={username}
              onChange={(event) => onUsernameChange(event.target.value)}
              type="text"
              placeholder="admin"
              className="ot-input"
            />
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[var(--muted-foreground)]">密码</span>
            <input
              value={password}
              onChange={(event) => onPasswordChange(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') onSubmit()
              }}
              type="password"
              placeholder="••••••••"
              className="ot-input"
            />
          </label>
        </div>
      </div>
      <div className="flex items-center justify-between gap-3 pt-1">
        <div className="flex items-center gap-2 text-[11px] text-[var(--muted-foreground)]">
          <label className="inline-flex cursor-pointer items-center gap-1.5 select-none">
            <input
              checked={rememberPassword}
              onChange={(event) => {
                onRememberPasswordChange(event.target.checked)
                onRememberChange()
              }}
              type="checkbox"
              className="rounded"
            />
            <span>记住密码（系统钥匙串）</span>
          </label>
          {hasSavedPassword && (
            <button
              type="button"
              className="cursor-pointer text-[var(--muted-foreground)] underline underline-offset-2 transition hover:text-[var(--foreground)]"
              onClick={onClearSaved}
            >
              清除
            </button>
          )}
        </div>
        <UiButton variant="primary" disabled={submitting} onClick={onSubmit}>
          <Cloud className="h-3.5 w-3.5" /> {submitting ? '连接中…' : '登录连接'}
        </UiButton>
      </div>
    </div>
  )
}
