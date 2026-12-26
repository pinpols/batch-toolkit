import { ref } from 'vue'

import {
  platformDeleteSavedPassword,
  platformLoadSavedPassword,
  platformSavePassword,
} from '@/lib/ipcOps'

const URL_STORAGE_KEY = 'ottok.platformBaseUrl'
const USER_STORAGE_KEY = 'ottok.platformUsername'
const REMEMBER_STORAGE_KEY = 'ottok.platformRememberPassword'

function loadStorage(key: string, fallback: string): string {
  try {
    return window.localStorage.getItem(key) || fallback
  } catch {
    return fallback
  }
}

function saveStorage(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // 忽略受限环境存储异常
  }
}

export function usePlatformCredentials() {
  const baseUrl = ref(loadStorage(URL_STORAGE_KEY, 'http://localhost:18080'))
  const username = ref(loadStorage(USER_STORAGE_KEY, ''))
  const password = ref('')
  const rememberPassword = ref(loadStorage(REMEMBER_STORAGE_KEY, 'true') !== 'false')
  const hasSavedPassword = ref(false)

  function persistRememberChoice() {
    saveStorage(REMEMBER_STORAGE_KEY, rememberPassword.value ? 'true' : 'false')
  }

  async function hydrateSavedPassword() {
    if (!rememberPassword.value || !baseUrl.value.trim() || !username.value.trim()) {
      hasSavedPassword.value = false
      return
    }
    const saved = await platformLoadSavedPassword(baseUrl.value.trim(), username.value.trim())
    if (saved) {
      password.value = saved
      hasSavedPassword.value = true
    } else {
      hasSavedPassword.value = false
    }
  }

  async function persistAfterLogin(url: string, user: string, pwd: string) {
    saveStorage(URL_STORAGE_KEY, url)
    saveStorage(USER_STORAGE_KEY, user)
    persistRememberChoice()
    if (rememberPassword.value) {
      try {
        await platformSavePassword(url, user, pwd)
        hasSavedPassword.value = true
      } catch {
        // 钥匙串受限时不影响登录成功
      }
    } else {
      await platformDeleteSavedPassword(url, user)
      hasSavedPassword.value = false
    }
  }

  async function clearSavedPassword() {
    await platformDeleteSavedPassword(baseUrl.value.trim(), username.value.trim())
    password.value = ''
    hasSavedPassword.value = false
  }

  return {
    baseUrl,
    username,
    password,
    rememberPassword,
    hasSavedPassword,
    persistRememberChoice,
    hydrateSavedPassword,
    persistAfterLogin,
    clearSavedPassword,
  }
}
